package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.contracts.BridgeFscpBootstrapStatus
import social.flora.ffi.contracts.FscpV2BackupOutcomeCode
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeCode
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2DeviceApproverStatus
import social.flora.ffi.contracts.FscpV2IdentityBindingVerdict
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2SafetyIdentityDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendAttemptOutcome
import social.flora.ffi.contracts.FscpV2SendRetryAction
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SenderDeviceStatus
import social.flora.i18n.FloraStrings
import social.flora.mobile.media.FSCP_MEDIA_BINARY_CONTENT_TYPE
import social.flora.mobile.media.FSCP_MEDIA_IMAGE_CONTENT_TYPE
import social.flora.mobile.media.FSCP_MEDIA_STREAM_CHUNK_SIZE
import social.flora.mobile.media.FscpMediaEncryption

const val FSCP_WIRE_PREFIX: String = "fscp1:"
const val FSCP_WIRE_PREFIX_V2: String = "fscp2:"
const val FSCP_SAFETY_NUMBER_HEX_LENGTH: Int = 128

// ---------------------------------------------------------------------------
// Bootstrap / banner / provisioning / unlock copy (RN messages/index.tsx,
// v2_provisioning_status.ts, fscp_unlock_sheet.tsx)
// ---------------------------------------------------------------------------

fun fscpBootstrapStatusFromBridge(status: BridgeFscpBootstrapStatus): FscpBootstrapStatus =
    when (status) {
        BridgeFscpBootstrapStatus.Ready -> FscpBootstrapStatus.READY
        BridgeFscpBootstrapStatus.NotInitialized -> FscpBootstrapStatus.NOT_INITIALIZED
        BridgeFscpBootstrapStatus.NeedsRestore -> FscpBootstrapStatus.NEEDS_RESTORE
        BridgeFscpBootstrapStatus.WrongPassword -> FscpBootstrapStatus.WRONG_PASSWORD
        BridgeFscpBootstrapStatus.BackupNotFound -> FscpBootstrapStatus.BACKUP_NOT_FOUND
        BridgeFscpBootstrapStatus.KeyMismatch -> FscpBootstrapStatus.KEY_MISMATCH
        BridgeFscpBootstrapStatus.OrphanLocalProfile -> FscpBootstrapStatus.ORPHAN_LOCAL_PROFILE
        BridgeFscpBootstrapStatus.RegistrationPending -> FscpBootstrapStatus.REGISTRATION_PENDING
        BridgeFscpBootstrapStatus.TransientError -> FscpBootstrapStatus.TRANSIENT_ERROR
    }

/** RN `fscpBannerMessage`: status -> banner copy + action (null outside the listed statuses). */
fun fscpBannerUi(status: FscpBootstrapStatus): FscpBannerUi? = when (status) {
    FscpBootstrapStatus.NEEDS_RESTORE -> FscpBannerUi(
        textKey = "mobile.messages.fscp.needs_restore",
        action = FscpBannerAction.ENTER_PASSWORD,
    )
    FscpBootstrapStatus.WRONG_PASSWORD -> FscpBannerUi(
        textKey = "mobile.messages.fscp.wrong_password",
        action = FscpBannerAction.ENTER_PASSWORD,
    )
    FscpBootstrapStatus.KEY_MISMATCH -> FscpBannerUi(
        textKey = "mobile.messages.fscp.key_mismatch",
        action = FscpBannerAction.ENTER_PASSWORD,
    )
    FscpBootstrapStatus.ORPHAN_LOCAL_PROFILE -> FscpBannerUi(
        textKey = "mobile.messages.fscp.orphan_local_profile",
        action = FscpBannerAction.PUBLISH,
    )
    FscpBootstrapStatus.BACKUP_NOT_FOUND -> FscpBannerUi(
        textKey = "mobile.messages.fscp.backup_not_found",
        action = FscpBannerAction.ENTER_PASSWORD,
    )
    FscpBootstrapStatus.REGISTRATION_PENDING -> FscpBannerUi(
        textKey = "mobile.messages.fscp.registration_pending",
        action = FscpBannerAction.RETRY,
    )
    FscpBootstrapStatus.READY,
    FscpBootstrapStatus.NOT_INITIALIZED,
    FscpBootstrapStatus.TRANSIENT_ERROR,
    -> null
}

/** RN `v2ProvisioningOwnsEncryption`. */
fun fscpProvisioningOwnsEncryption(provisioning: FscpProvisioningState): Boolean =
    provisioning.ownsEncryption

/** RN `v2ProvisioningBanner`: only the server lifecycle verdicts with guidance answer a banner. */
fun fscpProvisioningBanner(provisioning: FscpProvisioningState): FscpBannerUi? = when (provisioning) {
    FscpProvisioningState.NeedsBootstrap -> FscpBannerUi(
        textKey = "mobile.chat.encryption.not_configured",
    )
    FscpProvisioningState.Pending -> FscpBannerUi(
        textKey = "mobile.messages.fscp.provisioning_pending",
        action = FscpBannerAction.CHECK,
    )
    FscpProvisioningState.PasswordRequired -> FscpBannerUi(
        textKey = "mobile.chat.encryption.need_password",
        action = FscpBannerAction.ENTER_PASSWORD,
    )
    else -> null
}

/** RN list banner selection: v2 provisioning overrides the legacy v1 banner. */
fun fscpListBanner(state: FscpUiState): FscpBannerUi? {
    // Until the initial check has a verdict, neither the v1 status nor a stale v2 record may
    // answer the list: the first frames would otherwise claim that this device has no keys.
    if (state.initialCheck != FscpInitialCheck.SETTLED) return fscpInitialCheckGuidance(state)
    return when {
        // An unreadable v2 key backup answers with its own copy and the same password action, so a
        // password the user already submitted never leaves a stale "log in again" row.
        !fscpEncryptionReady(state) && fscpBackupUnreadable(state) -> FscpBannerUi(
            textKey = "mobile.chat.unlock.backup_unreadable",
            action = FscpBannerAction.ENTER_PASSWORD,
        )
        fscpProvisioningOwnsEncryption(state.provisioning) -> fscpProvisioningBanner(state.provisioning)
        else -> fscpBannerUi(state.status)
    }
}

/** Guidance row of an unresolved check: never the "no keys" prompt. */
fun fscpInitialCheckGuidance(state: FscpUiState): FscpBannerUi? = when (state.initialCheck) {
    FscpInitialCheck.CHECKING,
    FscpInitialCheck.SETTLED,
    -> null
    FscpInitialCheck.FAILED -> FscpBannerUi(
        textKey = "mobile.chat.unlock.network_error",
        action = FscpBannerAction.CHECK,
    )
    FscpInitialCheck.NO_USER -> FscpBannerUi(textKey = "mobile.chat.unlock.no_user")
}

/** Interim bootstrap/backup frames must not publish before the first verdict. */
fun fscpInterimEventDropped(state: FscpUiState): Boolean =
    state.initialCheck != FscpInitialCheck.SETTLED

/** Base delay of the automatic retry of an unresolved FSCP bootstrap check. */
internal const val FSCP_BOOTSTRAP_RETRY_BASE_MS: Long = 1_500L

/** Upper bound of the automatic retry backoff of an unresolved FSCP bootstrap check. */
internal const val FSCP_BOOTSTRAP_RETRY_MAX_MS: Long = 10_000L

/** Backoff before the automatic retry of an unresolved check, by consecutive attempt index. */
fun fscpBootstrapRetryDelayMs(attempt: Int): Long {
    val shift = attempt.coerceIn(0, 3)
    return (FSCP_BOOTSTRAP_RETRY_BASE_MS shl shift).coerceAtMost(FSCP_BOOTSTRAP_RETRY_MAX_MS)
}

/**
 * True for an unresolved initial check an automatic retry can settle: a transient failure
 * (network/FFI) or an owner still resolving on cold start. CHECKING is already in flight and
 * SETTLED needs no retry.
 */
fun fscpInitialCheckRetryable(check: FscpInitialCheck): Boolean =
    check == FscpInitialCheck.FAILED || check == FscpInitialCheck.NO_USER

/**
 * Verdict of the initial check after one refresh pass.
 *
 * A v2 verdict that owns encryption, or a v1 `READY` (local material is real), settles the check.
 * With a live provisioner an unproven v2 answer never falls back to a v1 `needs_restore`: only a
 * retry may prove anything. Without one, a real v1 answer settles as before.
 */
fun fscpInitialCheckAfterRefresh(
    current: FscpInitialCheck,
    v1Status: FscpBootstrapStatus?,
    provisioning: FscpProvisioningState,
    hasProvisioner: Boolean,
): FscpInitialCheck = when {
    current == FscpInitialCheck.SETTLED -> FscpInitialCheck.SETTLED
    fscpProvisioningOwnsEncryption(provisioning) -> FscpInitialCheck.SETTLED
    v1Status == FscpBootstrapStatus.READY -> FscpInitialCheck.SETTLED
    hasProvisioner -> FscpInitialCheck.FAILED
    v1Status != null -> FscpInitialCheck.SETTLED
    else -> FscpInitialCheck.FAILED
}

/**
 * True while the effective verdict is an unreadable v2 key backup.
 *
 * The raw provisioning failure counts until the record rule collapses it into `PasswordRequired`;
 * after that the backup rejection state carries the same verdict. A newer authoritative verdict
 * (`Pending`, `NeedsBootstrap`, an active device) is never overridden by the stale rejection.
 */
fun fscpBackupUnreadable(state: FscpUiState): Boolean = when (val provisioning = state.provisioning) {
    is FscpProvisioningState.Failed -> fscpProvisioningBackupUnreadable(provisioning)
    FscpProvisioningState.Active,
    FscpProvisioningState.AlreadyActive,
    FscpProvisioningState.Pending,
    FscpProvisioningState.NeedsBootstrap,
    -> false
    FscpProvisioningState.PasswordRequired,
    FscpProvisioningState.Unknown,
    FscpProvisioningState.Unavailable,
    -> fscpBackupRejectionIsUnreadable(state.backup)
}

/** One definition of the v2 “key backup did not open” failure across record, backup and UI state. */
fun fscpProvisioningBackupUnreadable(provisioning: FscpProvisioningState): Boolean =
    provisioning is FscpProvisioningState.Failed &&
        provisioning.stage == "backup" &&
        provisioning.code == "unreadable"

private fun fscpBackupRejectionIsUnreadable(backup: FscpBackupUiState): Boolean =
    backup is FscpBackupUiState.Rejected &&
        backup.messageKey == "mobile.chat.unlock.backup_unreadable"

/** RN auto-open predicate of the unlock sheet (`needsPassword`). */
fun fscpAutoOpenUnlock(state: FscpUiState): Boolean =
    state.initialCheck == FscpInitialCheck.SETTLED &&
        !fscpProvisioningOwnsEncryption(state.provisioning) &&
        (
            state.status == FscpBootstrapStatus.NEEDS_RESTORE ||
                state.status == FscpBootstrapStatus.WRONG_PASSWORD ||
                state.status == FscpBootstrapStatus.BACKUP_NOT_FOUND
            )

/**
 * RN `v2_provisioning_store.record`: only authoritative verdicts overwrite a known state.
 *
 * A v2 backup that fails to open under the account password (`failed` stage `backup`, code
 * `unreadable`) still proves the account lives on the v2 path, so it is recorded as
 * [FscpProvisioningState.PasswordRequired] instead of being discarded as a transient failure.
 * The raw verdict is kept apart so the unlock sheet can show the wrong-password error.
 */
fun fscpProvisioningRecord(
    current: FscpProvisioningState,
    candidate: FscpProvisioningState,
): FscpProvisioningState {
    val recorded = if (fscpProvisioningBackupUnreadable(candidate)) {
        FscpProvisioningState.PasswordRequired
    } else {
        candidate
    }
    return if (fscpProvisioningOwnsEncryption(recorded)) recorded else current
}

/** Builds the closed lifecycle verdict from a wire kind string (fixtures and host adapters). */
fun fscpProvisioningStateFor(
    kind: String,
    stage: String = "",
    code: String? = null,
): FscpProvisioningState = when (kind.trim()) {
    "unavailable" -> FscpProvisioningState.Unavailable
    "already-active" -> FscpProvisioningState.AlreadyActive
    "pending" -> FscpProvisioningState.Pending
    "active" -> FscpProvisioningState.Active
    "needs-bootstrap" -> FscpProvisioningState.NeedsBootstrap
    "password-required" -> FscpProvisioningState.PasswordRequired
    "failed" -> FscpProvisioningState.Failed(stage.trim(), code?.trim()?.takeIf { it.isNotEmpty() })
    else -> FscpProvisioningState.Unknown
}

/** Device encryption is usable: not [FSCP_READINESS_LOCKED] (v2 active, or legacy v1 ready). */
fun fscpEncryptionReady(state: FscpUiState): Boolean =
    fscpReadinessKey(state) != FSCP_READINESS_LOCKED

/** Stable values of [fscpReadinessKey]; also the row-loading effect keys. */
const val FSCP_READINESS_LOCKED: String = "locked"
const val FSCP_READINESS_LEGACY: String = "legacy"
const val FSCP_READINESS_V2_ACTIVE: String = "v2-active"

/**
 * Readiness discriminator for the row-loading effects. A boolean would miss the reload when the v2
 * backup FFI event publishes legacy `READY` before `Active`/`AlreadyActive` lands after
 * `history.sync`. Reloads once on legacy -> v2-active, treats `Active` and `AlreadyActive` as one
 * source, preserves the legacy path, and ignores unrelated state/FFI events.
 */
fun fscpReadinessKey(state: FscpUiState): String {
    // An unresolved check is never ready and stays on the locked key, so the row-loading effects
    // reload exactly once when the first verdict lands.
    if (state.initialCheck != FscpInitialCheck.SETTLED) return FSCP_READINESS_LOCKED
    val provisioning = state.provisioning
    return when {
        provisioning == FscpProvisioningState.Active ||
            provisioning == FscpProvisioningState.AlreadyActive -> FSCP_READINESS_V2_ACTIVE
        provisioning.ownsEncryption -> FSCP_READINESS_LOCKED
        state.status == FscpBootstrapStatus.READY -> FSCP_READINESS_LEGACY
        else -> FSCP_READINESS_LOCKED
    }
}

/** Unlock-sheet verdict of a v2 provisioning attempt that consumed the account password. */
fun fscpUnlockStateForProvisioning(provisioning: FscpProvisioningState): FscpUnlockUiState = when (provisioning) {
    FscpProvisioningState.Active,
    FscpProvisioningState.AlreadyActive,
    FscpProvisioningState.Pending,
    FscpProvisioningState.NeedsBootstrap,
    -> FscpUnlockUiState.Success
    FscpProvisioningState.PasswordRequired,
    FscpProvisioningState.Unknown,
    FscpProvisioningState.Unavailable,
    -> fscpUnlockStateForOutcome(MessagesFscpOutcome.FAILED)
    is FscpProvisioningState.Failed -> when {
        provisioning.stage == "backup" && provisioning.code == "missing" ->
            fscpUnlockStateForOutcome(MessagesFscpOutcome.BACKUP_NOT_FOUND)
        // A v2 backup that does not open is not a wrong account password: name the backup and
        // keep the sheet retryable.
        provisioning.stage == "backup" && provisioning.code == "unreadable" ->
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_unreadable", retryable = true)
        else -> fscpUnlockStateForOutcome(MessagesFscpOutcome.FAILED)
    }
}

// ---------------------------------------------------------------------------
// Unlock sheet state machine
// ---------------------------------------------------------------------------

fun fscpUnlockSubmitEnabled(password: String): Boolean = password.trim().isNotEmpty()

fun fscpUnlockIsBusy(state: FscpUnlockUiState): Boolean = state is FscpUnlockUiState.Submitting

fun fscpUnlockShouldClose(state: FscpUnlockUiState): Boolean = state is FscpUnlockUiState.Success

fun fscpUnlockErrorMessageKey(state: FscpUnlockUiState): String? =
    (state as? FscpUnlockUiState.Error)?.messageKey

/** RN `FscpUnlockSheet` local outcome -> unlock sheet state. */
fun fscpUnlockStateForOutcome(outcome: MessagesFscpOutcome): FscpUnlockUiState = when (outcome) {
    MessagesFscpOutcome.READY -> FscpUnlockUiState.Success
    MessagesFscpOutcome.WRONG_PASSWORD -> FscpUnlockUiState.Error(
        messageKey = "mobile.chat.unlock.wrong_password",
        retryable = true,
    )
    MessagesFscpOutcome.BACKUP_NOT_FOUND -> FscpUnlockUiState.Error(
        messageKey = "mobile.chat.unlock.backup_not_found",
        retryable = true,
    )
    MessagesFscpOutcome.FAILED -> FscpUnlockUiState.Error(
        messageKey = "mobile.chat.unlock.failed",
        retryable = true,
    )
}

/** Network/server failure is not a wrong password: keep the sheet retryable. */
fun fscpUnlockNetworkError(): FscpUnlockUiState = FscpUnlockUiState.Error(
    messageKey = "mobile.chat.unlock.network_error",
    retryable = true,
)

fun fscpUnlockNoUserError(): FscpUnlockUiState = FscpUnlockUiState.Error(
    messageKey = "mobile.chat.unlock.no_user",
    retryable = false,
)

/** Bootstrap result status -> unlock sheet state (`ready` closes, failures keep keys unsaved). */
fun fscpUnlockStateForStatus(status: FscpBootstrapStatus): FscpUnlockUiState = when (status) {
    FscpBootstrapStatus.READY -> FscpUnlockUiState.Success
    FscpBootstrapStatus.WRONG_PASSWORD -> fscpUnlockStateForOutcome(MessagesFscpOutcome.WRONG_PASSWORD)
    FscpBootstrapStatus.BACKUP_NOT_FOUND -> fscpUnlockStateForOutcome(MessagesFscpOutcome.BACKUP_NOT_FOUND)
    FscpBootstrapStatus.TRANSIENT_ERROR -> fscpUnlockNetworkError()
    else -> fscpUnlockStateForOutcome(MessagesFscpOutcome.FAILED)
}

// ---------------------------------------------------------------------------
// Backup / bootstrap outcomes (v2)
// ---------------------------------------------------------------------------

fun fscpBackupCodeName(code: FscpV2BackupOutcomeCode?): String? = when (code) {
    FscpV2BackupOutcomeCode.Unreadable -> "unreadable"
    FscpV2BackupOutcomeCode.RevisionBelowWatermark -> "revisionBelowWatermark"
    FscpV2BackupOutcomeCode.RevisionBelowPin -> "revisionBelowPin"
    FscpV2BackupOutcomeCode.EpochMismatch -> "epochMismatch"
    FscpV2BackupOutcomeCode.RevisionConflict -> "revisionConflict"
    FscpV2BackupOutcomeCode.Malformed -> "malformed"
    FscpV2BackupOutcomeCode.DeviceMaterial -> "deviceMaterial"
    FscpV2BackupOutcomeCode.Unknown -> "unknown"
    null -> null
}

fun fscpBootstrapCodeName(code: FscpV2BootstrapOutcomeCode?): String? = when (code) {
    FscpV2BootstrapOutcomeCode.NotAllowed -> "notAllowed"
    FscpV2BootstrapOutcomeCode.StepUpRequired -> "stepUpRequired"
    FscpV2BootstrapOutcomeCode.RevisionConflict -> "revisionConflict"
    FscpV2BootstrapOutcomeCode.EpochMismatch -> "epochMismatch"
    FscpV2BootstrapOutcomeCode.IdentityConflict -> "identityConflict"
    FscpV2BootstrapOutcomeCode.UnsupportedVersion -> "unsupportedVersion"
    FscpV2BootstrapOutcomeCode.KdfNotAllowed -> "kdfNotAllowed"
    FscpV2BootstrapOutcomeCode.Unknown -> "unknown"
    null -> null
}

/** Closed UI mapping of `fscp.v2.backupOutcome`: never carries a password, key or plaintext. */
fun fscpBackupOutcomeUi(dto: FscpV2BackupOutcomeDto): FscpBackupUiState = when (dto.status) {
    FscpV2BackupOutcomeStatus.Restored -> FscpBackupUiState.Restored(dto.epochsApplied)
    FscpV2BackupOutcomeStatus.Rotated -> FscpBackupUiState.Rotated(dto.backupRevision)
    FscpV2BackupOutcomeStatus.Missing -> FscpBackupUiState.Missing
    FscpV2BackupOutcomeStatus.Rejected -> {
        val code = fscpBackupCodeName(dto.code)
        FscpBackupUiState.Rejected(
            code = code,
            messageKey = if (dto.code == FscpV2BackupOutcomeCode.Unreadable) {
                "mobile.chat.unlock.backup_unreadable"
            } else {
                "mobile.chat.unlock.failed"
            },
        )
    }
}

fun fscpBackupFailure(code: String?, messageKey: String): FscpBackupUiState =
    FscpBackupUiState.Rejected(code = code, messageKey = messageKey)

/**
 * Raw provisioning verdict -> backup rejection state. The record rule collapses a v2 unreadable
 * backup into `PasswordRequired`, so the raw code travels next to it and the sheet, list and
 * thread keep the specific backup copy even when no FFI event carries the verdict.
 */
fun fscpBackupStateForProvisioning(provisioning: FscpProvisioningState): FscpBackupUiState? =
    if (fscpProvisioningBackupUnreadable(provisioning)) {
        fscpBackupFailure("unreadable", "mobile.chat.unlock.backup_unreadable")
    } else {
        null
    }

fun fscpUnlockStateForBackup(backup: FscpBackupUiState): FscpUnlockUiState? = when (backup) {
    FscpBackupUiState.Idle,
    FscpBackupUiState.Restoring,
    is FscpBackupUiState.Rotated,
    -> null
    is FscpBackupUiState.Restored -> FscpUnlockUiState.Success
    FscpBackupUiState.Missing -> fscpUnlockStateForOutcome(MessagesFscpOutcome.BACKUP_NOT_FOUND)
    is FscpBackupUiState.Rejected -> FscpUnlockUiState.Error(
        messageKey = backup.messageKey,
        retryable = true,
    )
}

fun fscpStatusForBackup(backup: FscpBackupUiState): FscpBootstrapStatus? = when (backup) {
    is FscpBackupUiState.Restored -> FscpBootstrapStatus.READY
    FscpBackupUiState.Missing -> FscpBootstrapStatus.BACKUP_NOT_FOUND
    is FscpBackupUiState.Rejected -> when (backup.messageKey) {
        "mobile.chat.unlock.wrong_password" -> FscpBootstrapStatus.WRONG_PASSWORD
        "mobile.chat.unlock.backup_unreadable" -> FscpBootstrapStatus.NEEDS_RESTORE
        else -> null
    }
    else -> null
}

fun fscpBootstrapOutcomeUi(dto: FscpV2BootstrapOutcomeDto): FscpBootstrapOutcomeUi =
    when (dto.status) {
        FscpV2BootstrapStatus.Bootstrapped -> FscpBootstrapOutcomeUi.Bootstrapped(
            newKeyEpochId = dto.newKeyEpochId?.takeIf { it.isNotBlank() },
        )
        FscpV2BootstrapStatus.Rejected -> FscpBootstrapOutcomeUi.Rejected(
            code = fscpBootstrapCodeName(dto.code),
            messageKey = "mobile.chat.unlock.failed",
        )
    }

// ---------------------------------------------------------------------------
// Safety number (RN v2_safety_ui.ts / v2_safety_number_modal.tsx)
// ---------------------------------------------------------------------------

sealed interface FscpSafetyRequestResult {
    data class Ready(val request: FscpV2SafetyNumberRequest) : FscpSafetyRequestResult

    data class Unavailable(val reason: ThreadSafetyUnavailableReason) : FscpSafetyRequestResult
}

fun fscpSafetyFormatNumber(hex: String?): String? {
    val trimmed = hex?.trim().orEmpty()
    if (trimmed.length != FSCP_SAFETY_NUMBER_HEX_LENGTH) return null
    return formatThreadSafetyNumber(trimmed)
}

/** RN guard order: blank params, missing peer identity, missing own identity. */
fun fscpSafetyRequest(
    conversationUuid: String,
    ownIdentity: FscpV2SafetyIdentityDto?,
    peerIdentity: FscpV2SafetyIdentityDto?,
): FscpSafetyRequestResult {
    val conversation = conversationUuid.trim()
    if (conversation.isEmpty()) {
        return FscpSafetyRequestResult.Unavailable(ThreadSafetyUnavailableReason.PARAMS)
    }
    if (peerIdentity == null) {
        return FscpSafetyRequestResult.Unavailable(ThreadSafetyUnavailableReason.PEER_IDENTITY)
    }
    if (ownIdentity == null) {
        return FscpSafetyRequestResult.Unavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY)
    }
    return FscpSafetyRequestResult.Ready(
        FscpV2SafetyNumberRequest(
            conversationUuid = conversation,
            first = ownIdentity,
            second = peerIdentity,
        ),
    )
}

/**
 * Derive the ready safety state from a number and the previously shown state: the same number
 * keeps the stored status/verified flag, a different one resets to `CHANGED` without verification.
 */
fun fscpSafetyReadyState(
    hex: String?,
    previous: ThreadSafetyViewState,
): ThreadSafetyViewState {
    val groups = fscpSafetyFormatNumber(hex) ?: return ThreadSafetyViewState.Error
    return when (previous) {
        is ThreadSafetyViewState.Ready -> {
            if (previous.groups == groups) {
                previous
            } else {
                ThreadSafetyViewState.Ready(
                    groups = groups,
                    status = ThreadSafetyStatus.CHANGED,
                    verified = false,
                )
            }
        }
        else -> ThreadSafetyViewState.Ready(
            groups = groups,
            status = ThreadSafetyStatus.NEW,
            verified = false,
        )
    }
}

/** RN `markVerified` success path: status becomes UNCHANGED and verified=true. */
fun fscpSafetyVerify(state: ThreadSafetyViewState): ThreadSafetyViewState =
    threadSafetyVerifyLocal(state)

fun fscpSafetyUnavailable(reason: ThreadSafetyUnavailableReason): ThreadSafetyViewState =
    ThreadSafetyViewState.Unavailable(reason)

// ---------------------------------------------------------------------------
// Identity warnings (RN v2_identity_warnings.ts / v2_chat_warnings.ts)
// ---------------------------------------------------------------------------

private fun normalizeFscpId(value: String): String = value.trim().lowercase()

private fun warningKey(warning: FscpIdentityWarning): String =
    "${normalizeFscpId(warning.peerUserUuid)}\u0000" +
        "${normalizeFscpId(warning.senderDeviceUuid)}\u0000${warning.kind}"

/** Merge one warning into a peer-scoped list with dedupe and the 20-record cap. */
fun fscpMergeIdentityWarning(
    current: List<FscpIdentityWarning>,
    incoming: FscpIdentityWarning,
): List<FscpIdentityWarning> {
    val key = warningKey(incoming)
    if (current.any { warningKey(it) == key }) return current
    val merged = current + incoming
    return if (merged.size > FSCP_IDENTITY_WARNING_LIMIT) {
        merged.takeLast(FSCP_IDENTITY_WARNING_LIMIT)
    } else {
        merged
    }
}

/** RN `recordV2IdentityWarning`: only `rebind` enters the queue; bound/firstContact are ignored. */
fun fscpMergeIdentityVerdict(
    current: List<FscpIdentityWarning>,
    verdict: FscpIdentityVerdict,
    peerUserUuid: String,
    senderDeviceUuid: String,
    peerDisplayName: String = "",
): List<FscpIdentityWarning> {
    if (verdict != FscpIdentityVerdict.REBIND) return current
    val peer = normalizeFscpId(peerUserUuid)
    val device = normalizeFscpId(senderDeviceUuid)
    if (peer.isEmpty() || device.isEmpty()) return current
    return fscpMergeIdentityWarning(
        current,
        FscpIdentityWarning(
            peerUserUuid = peer,
            senderDeviceUuid = device,
            kind = FscpIdentityWarningKind.REBIND,
            peerDisplayName = peerDisplayName.trim(),
        ),
    )
}

fun fscpIsIdentityWarningForPeer(warning: FscpIdentityWarning, peerUserUuid: String): Boolean {
    val peer = normalizeFscpId(peerUserUuid)
    if (peer.isEmpty()) return false
    return normalizeFscpId(warning.peerUserUuid) == peer
}

fun fscpFilterIdentityWarnings(
    warnings: List<FscpIdentityWarning>,
    peerUserUuid: String,
): List<FscpIdentityWarning> {
    if (normalizeFscpId(peerUserUuid).isEmpty()) return emptyList()
    return warnings.filter { fscpIsIdentityWarningForPeer(it, peerUserUuid) }
}

/** The banner renders at most the first two warnings. */
fun fscpVisibleIdentityWarnings(warnings: List<FscpIdentityWarning>): List<FscpIdentityWarning> =
    warnings.take(FSCP_IDENTITY_WARNING_SHOWN_MAX)

fun fscpIdentityWarningTextKey(kind: FscpIdentityWarningKind): String = when (kind) {
    FscpIdentityWarningKind.FIRST_CONTACT -> "mobile.chat.safety.first_contact"
    FscpIdentityWarningKind.REBIND -> "mobile.chat.safety.key_changed"
}

/** Blank peer names fall back to the genitive «собеседника» slot. */
fun fscpIdentityWarningName(peerDisplayName: String, fallback: String): String =
    peerDisplayName.trim().ifEmpty { fallback }

/** Process-local, owner-scoped queue capped at 20 records; memory only. */
class FscpIdentityWarningQueue {
    private val byOwner = mutableMapOf<String, MutableList<FscpIdentityWarning>>()

    /**
     * Record one verdict. Non-rebind verdicts, blank ids and duplicates are ignored;
     * true is returned only when a new warning entered the queue.
     */
    @Synchronized
    fun record(
        ownerUserUuid: String,
        verdict: FscpIdentityVerdict,
        peerUserUuid: String,
        senderDeviceUuid: String,
        peerDisplayName: String = "",
    ): FscpIdentityWarning? {
        if (verdict != FscpIdentityVerdict.REBIND) return null
        val owner = normalizeFscpId(ownerUserUuid)
        val peer = normalizeFscpId(peerUserUuid)
        val device = normalizeFscpId(senderDeviceUuid)
        if (owner.isEmpty() || peer.isEmpty() || device.isEmpty()) return null
        val list = byOwner.getOrPut(owner) { mutableListOf() }
        val record = FscpIdentityWarning(
            peerUserUuid = peer,
            senderDeviceUuid = device,
            kind = FscpIdentityWarningKind.REBIND,
            peerDisplayName = peerDisplayName.trim(),
        )
        val key = warningKey(record)
        if (list.any { warningKey(it) == key }) return null
        list.add(record)
        while (list.size > FSCP_IDENTITY_WARNING_LIMIT) list.removeAt(0)
        return record
    }

    @Synchronized
    fun drain(ownerUserUuid: String): List<FscpIdentityWarning> {
        val owner = normalizeFscpId(ownerUserUuid)
        val taken = byOwner.remove(owner) ?: return emptyList()
        return taken.toList()
    }

    @Synchronized
    fun clear() {
        byOwner.clear()
    }
}

// ---------------------------------------------------------------------------
// Preview decrypt (RN v2_preview.ts / use_messages_list_preview_decrypt.ts)
// ---------------------------------------------------------------------------

private const val FSCP_BASE64URL_ALPHABET =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

/** Strict unpadded/padded base64url decode; returns `null` on invalid characters or length. */
internal fun fscpDecodeBase64Url(body: String): ByteArray? {
    val cleaned = body.trim().trimEnd('=')
    if (cleaned.isEmpty() || cleaned.length % 4 == 1) return null
    val out = java.io.ByteArrayOutputStream(cleaned.length * 3 / 4)
    var buffer = 0
    var bits = 0
    for (ch in cleaned) {
        val value = FSCP_BASE64URL_ALPHABET.indexOf(ch)
        if (value < 0) return null
        buffer = (buffer shl 6) or value
        bits += 6
        if (bits >= 8) {
            bits -= 8
            out.write((buffer shr bits) and 0xFF)
        }
    }
    return out.toByteArray()
}

fun fscpIsV2Wire(wire: String?): Boolean =
    wire?.trim()?.startsWith(FSCP_WIRE_PREFIX_V2) == true

/** Legacy `fscp1:` DM wire; after the v2 cutover it only opens from restored history. */
fun fscpIsV1Wire(wire: String?): Boolean =
    wire?.trim()?.startsWith(FSCP_WIRE_PREFIX) == true

fun fscpIsWire(wire: String?): Boolean {
    val trimmed = wire?.trim() ?: return false
    return trimmed.startsWith(FSCP_WIRE_PREFIX) || trimmed.startsWith(FSCP_WIRE_PREFIX_V2)
}

private val FSCP_CANONICAL_UUID_PATTERN =
    Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
private val FSCP_STRICT_BASE64URL_PATTERN = Regex("^[A-Za-z0-9_-]+$")

private fun fscpReadCanonicalUuid(value: JsonElement?): String? {
    val primitive = value as? JsonPrimitive ?: return null
    if (!primitive.isString) return null
    val text = primitive.content
    if (text != text.trim().lowercase()) return null
    return text.takeIf { FSCP_CANONICAL_UUID_PATTERN.matches(it) }
}

private fun fscpReadStrictBase64Url(value: JsonElement?, expectedBytes: Int): String? {
    val primitive = value as? JsonPrimitive ?: return null
    if (!primitive.isString) return null
    val text = primitive.content
    if (!FSCP_STRICT_BASE64URL_PATTERN.matches(text)) return null
    val bytes = fscpDecodeBase64Url(text) ?: return null
    return if (bytes.size == expectedBytes) text else null
}

/** RN `readV2DeviceBundleIdentity`: public account identity of a `UserDeviceKey` bundle. */
fun fscpReadBundleIdentity(bundle: JsonObject): FscpV2SafetyIdentityDto? {
    val userUuid = fscpReadCanonicalUuid(bundle["userUuid"]) ?: return null
    val keyEpochId = fscpReadCanonicalUuid(bundle["keyEpochId"]) ?: return null
    val account = bundle["accountIdentity"] as? JsonObject ?: return null
    val ed25519 = fscpReadStrictBase64Url(
        account["ed25519PublicKeyBase64Url"],
        expectedBytes = 32,
    ) ?: return null
    val mlDsa65 = fscpReadStrictBase64Url(
        account["mlDsa65PublicKeyBase64Url"],
        expectedBytes = 1952,
    ) ?: return null
    return FscpV2SafetyIdentityDto(
        ed25519PublicKeyBase64Url = ed25519,
        keyEpochId = keyEpochId,
        mlDsa65PublicKeyBase64Url = mlDsa65,
        userUuid = userUuid,
    )
}

/** RN `readV2WireSenderIdentity`: peer public identity from `senderDeviceKeyBundle`. */
fun fscpReadWireSenderIdentity(wire: String?): FscpV2SafetyIdentityDto? {
    val trimmed = wire?.trim() ?: return null
    if (!trimmed.startsWith(FSCP_WIRE_PREFIX_V2)) return null
    val bytes = fscpDecodeBase64Url(trimmed.removePrefix(FSCP_WIRE_PREFIX_V2)) ?: return null
    val parsed = try {
        kotlinx.serialization.json.Json.parseToJsonElement(String(bytes, Charsets.UTF_8))
    } catch (_: IllegalArgumentException) {
        return null
    }
    val obj = parsed as? JsonObject ?: return null
    val bundle = obj["senderDeviceKeyBundle"] as? JsonObject ?: return null
    val identity = fscpReadBundleIdentity(bundle) ?: return null
    val sender = obj["senderUserUuid"]
    if (sender != null && sender !is kotlinx.serialization.json.JsonNull) {
        val primitive = sender as? JsonPrimitive
        if (primitive == null || !primitive.isString) return null
        val text = primitive.content
        if (text.isNotEmpty()) {
            val canonical = fscpReadCanonicalUuid(sender) ?: return null
            if (canonical != identity.userUuid) return null
        }
    }
    return identity
}

/** RN `readV2WireSenderFacts`: only non-blank top-level sender ids prove the wire usable. */
fun fscpReadV2WireSenderFacts(wire: String?): FscpWireSenderFacts? {
    val trimmed = wire?.trim() ?: return null
    if (!trimmed.startsWith(FSCP_WIRE_PREFIX_V2)) return null
    val bytes = fscpDecodeBase64Url(trimmed.removePrefix(FSCP_WIRE_PREFIX_V2)) ?: return null
    val parsed = try {
        kotlinx.serialization.json.Json.parseToJsonElement(String(bytes, Charsets.UTF_8))
    } catch (_: IllegalArgumentException) {
        return null
    }
    val obj = parsed as? JsonObject ?: return null
    val senderUserUuid = (obj["senderUserUuid"] as? JsonPrimitive)
        ?.takeIf { it.isString }
        ?.content
        ?.trim()
        .orEmpty()
    val senderDeviceUuid = (obj["senderDeviceUuid"] as? JsonPrimitive)
        ?.takeIf { it.isString }
        ?.content
        ?.trim()
        .orEmpty()
    if (senderUserUuid.isEmpty() || senderDeviceUuid.isEmpty()) return null
    return FscpWireSenderFacts(
        senderUserUuid = senderUserUuid,
        senderDeviceUuid = senderDeviceUuid,
    )
}

/** Newest inbound v2 wire of a thread given rows oldest-first (RN `selectPeerSafetyWire`). */
fun fscpSelectPeerWireOldestFirst(rows: List<Pair<Boolean, String?>>): String? {
    for (index in rows.indices.reversed()) {
        val (isFromMe, payload) = rows[index]
        if (isFromMe) continue
        val wire = payload?.trim().orEmpty()
        if (fscpIsV2Wire(wire)) return wire
    }
    return null
}

/** Compact `blocks` plaintext envelope (v2 host text composition, §6.2). */
fun fscpTextPlaintextJson(text: String, clientCreatedAt: String): JsonObject =
    buildJsonObject {
        put("type", "blocks")
        put("version", 2)
        put("blocks", buildJsonArray {
            add(buildJsonObject {
                put("kind", "text")
                put("body", text)
            })
        })
        put("clientCreatedAt", clientCreatedAt)
        put("frankingKeyBase64Url", JsonNull)
    }

private fun readStringField(element: JsonElement, field: String): String? =
    ((element as? JsonObject)?.get(field) as? JsonPrimitive)
        ?.takeIf { it.isString }
        ?.content

/** First non-blank text block of a decrypted compact plaintext JSON; never throws. */
fun fscpPreviewText(plaintextJson: String?): String? {
    val body = plaintextJson?.trim().orEmpty()
    if (body.isEmpty()) return null
    val parsed = try {
        kotlinx.serialization.json.Json.parseToJsonElement(body)
    } catch (_: IllegalArgumentException) {
        return null
    }
    val obj = parsed as? JsonObject ?: return null
    val blocks = obj["blocks"] as? JsonArray
    if (blocks != null) {
        for (block in blocks) {
            if (readStringField(block, "kind") != "text") continue
            val text = readStringField(block, "body")?.trim().orEmpty()
            if (text.isNotEmpty()) return text
        }
        return null
    }
    if (readStringField(obj, "type") == "text") {
        val text = readStringField(obj, "body")?.trim().orEmpty()
        if (text.isNotEmpty()) return text
    }
    return null
}

/** Text, image and voice blocks of one decrypted compact plaintext JSON. */
internal data class FscpPlaintextContent(
    val text: String?,
    val images: List<FscpPlaintextImage>,
    val voices: List<FscpPlaintextVoice> = emptyList(),
)

internal fun fscpPlaintextContent(plaintextJson: String?): FscpPlaintextContent? {
    val body = plaintextJson?.trim().orEmpty()
    if (body.isEmpty()) return null
    val parsed = try {
        kotlinx.serialization.json.Json.parseToJsonElement(body)
    } catch (_: IllegalArgumentException) {
        return null
    }
    val obj = parsed as? JsonObject ?: return null
    return fscpPlaintextContent(obj)
}

internal fun fscpPlaintextContent(obj: JsonObject): FscpPlaintextContent? {
    val blocks = obj["blocks"] as? JsonArray
    if (blocks != null) {
        var text: String? = null
        val images = ArrayList<FscpPlaintextImage>()
        val voices = ArrayList<FscpPlaintextVoice>()
        for (block in blocks) {
            val blockObject = block as? JsonObject ?: continue
            when (readStringField(blockObject, "kind")) {
                "text" -> if (text == null) {
                    val value = readStringField(blockObject, "body")?.trim().orEmpty()
                    if (value.isNotEmpty()) text = value
                }
                "image" -> fscpReadPlaintextImage(blockObject)?.let { images += it }
                "voice" -> fscpReadPlaintextVoice(blockObject)?.let { voices += it }
            }
        }
        return FscpPlaintextContent(text = text, images = images, voices = voices)
    }
    if (readStringField(obj, "type") == "text") {
        val value = readStringField(obj, "body")?.trim().orEmpty()
        return FscpPlaintextContent(
            text = value.ifEmpty { null },
            images = emptyList(),
            voices = emptyList(),
        )
    }
    return null
}

private fun fscpReadPlaintextImage(obj: JsonObject): FscpPlaintextImage? {
    val assetUuid = readStringField(obj, "assetUuid")?.trim()?.takeIf { it.isNotEmpty() }
        ?: return null
    // §6.2 strips display fields from the wire: a v2 image block carries only `kind`,
    // `assetUuid` and `encryption`. v2 images are FRI-encoded, so that is the reader default.
    val contentType = readStringField(obj, "contentType")?.trim()?.takeIf { it.isNotEmpty() }
        ?: FSCP_MEDIA_IMAGE_CONTENT_TYPE
    val encryption = fscpReadMediaEncryption(obj["encryption"]) ?: return null
    return FscpPlaintextImage(
        assetUuid = assetUuid,
        contentType = contentType,
        encryption = encryption,
    )
}

private fun fscpReadPlaintextVoice(obj: JsonObject): FscpPlaintextVoice? {
    val assetUuid = readStringField(obj, "assetUuid")?.trim()?.takeIf { it.isNotEmpty() }
        ?: return null
    // §6.2 strips display fields from the wire: a v2 voice block carries only `kind`,
    // `assetUuid` and `encryption`. Readers keep neutral display defaults; the player or
    // the local own-copy supplies the real duration/content type.
    val contentType = readStringField(obj, "contentType")?.trim()?.takeIf { it.isNotEmpty() }
        ?: FSCP_MEDIA_BINARY_CONTENT_TYPE
    val durationMs = (readNumberField(obj, "durationMs") ?: 0L).coerceAtLeast(0L)
    val waveform = (obj["waveform"] as? JsonArray)
        ?.mapNotNull { item ->
            val primitive = item as? JsonPrimitive ?: return@mapNotNull null
            if (primitive.isString) null else primitive.content.toFloatOrNull()
        }
        .orEmpty()
    val encryption = fscpReadMediaEncryption(obj["encryption"]) ?: return null
    return FscpPlaintextVoice(
        assetUuid = assetUuid,
        contentType = contentType,
        encryption = encryption,
        durationMs = durationMs,
        waveform = waveform,
    )
}


/** Port of `normalizeMediaEncryption` (`products/fscp/ts/src/envelope.ts`). */
internal fun fscpReadMediaEncryption(raw: JsonElement?): FscpMediaEncryption? {
    val obj = raw as? JsonObject ?: return null
    return when (readStringField(obj, "algorithm")) {
        "aes-gcm" -> {
            val key = readStringField(obj, "keyBase64Url") ?: return null
            val nonce = readStringField(obj, "nonceBase64Url") ?: return null
            FscpMediaEncryption.AesGcm(keyBase64Url = key, nonceBase64Url = nonce)
        }
        "xchacha20-poly1305-stream" -> {
            if (readNumberField(obj, "version") != 2L) return null
            val key = readStringField(obj, "keyBase64Url") ?: return null
            val header = readStringField(obj, "headerBase64Url") ?: return null
            if (readNumberField(obj, "chunkSize") != FSCP_MEDIA_STREAM_CHUNK_SIZE.toLong()) return null
            val size = readNumberField(obj, "size") ?: return null
            if (size < 0L) return null
            FscpMediaEncryption.XChaCha20StreamV2(
                keyBase64Url = key,
                headerBase64Url = header,
                chunkSize = FSCP_MEDIA_STREAM_CHUNK_SIZE,
                size = size,
            )
        }
        else -> null
    }
}

private fun readNumberField(element: JsonObject, field: String): Long? {
    val primitive = element[field] as? JsonPrimitive ?: return null
    if (primitive.isString) return null
    return primitive.content.toLongOrNull()
}

private fun fscpPreviewStateFromPlaintext(plaintextJson: String?): FscpPreviewUiState? {
    val content = fscpPlaintextContent(plaintextJson) ?: return null
    if (content.text != null) return FscpPreviewUiState.Ready(content.text)
    if (content.images.isNotEmpty()) return FscpPreviewUiState.Media
    if (content.voices.isNotEmpty()) return FscpPreviewUiState.Voice
    return null
}

/** The UI-safe preview state of one non-persisting receive verdict. */
fun fscpPreviewStateFromReceived(dto: FscpV2ReceivedDto): FscpPreviewUiState = when (dto.outcome) {
    FscpV2ReceiveOutcome.Opened,
    FscpV2ReceiveOutcome.Stored,
    -> fscpPreviewStateFromPlaintext(dto.plaintextJson) ?: FscpPreviewUiState.Failed
    FscpV2ReceiveOutcome.Dropped -> FscpPreviewUiState.Unavailable
    FscpV2ReceiveOutcome.Rejected -> FscpPreviewUiState.Failed
}

/** Preview status of one list row before/without a resolved preview. */
fun fscpConversationPreviewState(
    conversation: MessagesConversation,
    resolved: FscpPreviewUiState? = null,
): FscpPreviewUiState {
    if (!conversation.lastMessageContent.isNullOrBlank()) {
        return FscpPreviewUiState.Passthrough
    }
    if (resolved != null) return resolved
    val wire = conversation.lastMessageWire?.trim().orEmpty()
    if (wire.isNotEmpty()) {
        return when {
            fscpIsV2Wire(wire) -> FscpPreviewUiState.Unavailable
            fscpIsWire(wire) -> FscpPreviewUiState.Decrypting
            else -> FscpPreviewUiState.Passthrough
        }
    }
    return if (conversation.lastMessageEncryptedForMe) {
        FscpPreviewUiState.Decrypting
    } else {
        FscpPreviewUiState.Passthrough
    }
}

/** Text a list row renders for a resolved preview state (`null` keeps the plain row logic). */
fun fscpPreviewDisplay(state: FscpPreviewUiState?, strings: FloraStrings): String? = when (state) {
    null,
    FscpPreviewUiState.Passthrough,
    -> null
    is FscpPreviewUiState.Ready -> state.text
    else -> state.placeholderKey?.let { strings.get(it) }
}

/** Receive request builder with the solid defaults the web path ships when no registry is wired. */
fun fscpBuildReceiveRequest(
    ownerUserUuid: String,
    wire: String,
    nowUnixSeconds: Long,
    senderFacts: FscpWireSenderFacts? = fscpReadV2WireSenderFacts(wire),
): FscpV2ReceiveDmRequest? {
    val owner = ownerUserUuid.trim()
    if (owner.isEmpty()) return null
    val trimmed = wire.trim()
    if (!fscpIsV2Wire(trimmed)) return null
    val facts = senderFacts ?: return null
    return FscpV2ReceiveDmRequest(
        ownerUserUuid = owner,
        wire = trimmed,
        senderUserUuid = facts.senderUserUuid,
        senderDeviceUuid = facts.senderDeviceUuid,
        senderDeviceStatus = FscpV2SenderDeviceStatus.Active,
        senderEpochCurrent = true,
        senderBundleRevisionRetained = true,
        receivedAtUnixSeconds = nowUnixSeconds.coerceAtLeast(0L),
    )
}

fun fscpReceiveVerdict(verdict: FscpV2IdentityBindingVerdict?): FscpIdentityVerdict? =
    when (verdict) {
        FscpV2IdentityBindingVerdict.Bound -> FscpIdentityVerdict.BOUND
        FscpV2IdentityBindingVerdict.FirstContact -> FscpIdentityVerdict.FIRST_CONTACT
        null -> null
    }

// ---------------------------------------------------------------------------
// Exact-wire retry (RN v2_send_flow.ts)
// ---------------------------------------------------------------------------

fun fscpTransportBackoffMs(retryIndex: Int): Long =
    FSCP_SEND_TRANSPORT_BACKOFF_MS * (1L shl retryIndex.coerceAtLeast(0))

fun fscpSendRetryActionFromBridge(action: FscpV2SendRetryAction): FscpSendRetryAction =
    when (action) {
        FscpV2SendRetryAction.ClearStored -> FscpSendRetryAction.CLEAR_STORED
        FscpV2SendRetryAction.RetryPersistedWire -> FscpSendRetryAction.RETRY_PERSISTED_WIRE
        FscpV2SendRetryAction.Rebuild -> FscpSendRetryAction.REBUILD
        FscpV2SendRetryAction.Fail -> FscpSendRetryAction.FAIL
    }

fun fscpSendAttemptOutcomeFromBridge(outcome: FscpV2SendAttemptOutcome): FscpSendAttemptOutcome =
    when (outcome) {
        FscpV2SendAttemptOutcome.Acked -> FscpSendAttemptOutcome.ACKED
        FscpV2SendAttemptOutcome.TransportFailure -> FscpSendAttemptOutcome.TRANSPORT_FAILURE
        FscpV2SendAttemptOutcome.RecipientsIncomplete -> FscpSendAttemptOutcome.RECIPIENTS_INCOMPLETE
        FscpV2SendAttemptOutcome.MessageUuidConflict -> FscpSendAttemptOutcome.MESSAGE_UUID_CONFLICT
        FscpV2SendAttemptOutcome.Rejected -> FscpSendAttemptOutcome.REJECTED
    }

fun fscpSendRetryDecision(dto: FscpV2SendRetryDto): FscpSendRetryDecision =
    FscpSendRetryDecision(
        action = fscpSendRetryActionFromBridge(dto.action),
        code = dto.code?.takeIf { it.isNotBlank() },
        messageUuid = dto.messageUuid,
        newMessageUuid = dto.newMessageUuid?.takeIf { it.isNotBlank() },
        wire = dto.wire?.takeIf { it.isNotBlank() },
    )

fun fscpBuildSendRetryRequest(
    ownerUserUuid: String,
    messageUuid: String,
    outcome: FscpSendAttemptOutcome,
    regeneratedMessageUuid: String,
): FscpV2SendRetryRequest = FscpV2SendRetryRequest(
    messageUuid = messageUuid,
    outcome = when (outcome) {
        FscpSendAttemptOutcome.ACKED -> FscpV2SendAttemptOutcome.Acked
        FscpSendAttemptOutcome.TRANSPORT_FAILURE -> FscpV2SendAttemptOutcome.TransportFailure
        FscpSendAttemptOutcome.RECIPIENTS_INCOMPLETE -> FscpV2SendAttemptOutcome.RecipientsIncomplete
        FscpSendAttemptOutcome.MESSAGE_UUID_CONFLICT -> FscpV2SendAttemptOutcome.MessageUuidConflict
        FscpSendAttemptOutcome.REJECTED -> FscpV2SendAttemptOutcome.Rejected
    },
    ownerUserUuid = ownerUserUuid,
    regeneratedMessageUuid = regeneratedMessageUuid,
)

/** Honor the kernel decision and the local retry/rebuild budgets (`SEND_V2_MAX_*`). */
fun fscpSendStep(
    decision: FscpSendRetryDecision,
    transportRetries: Int,
    rebuilds: Int,
): FscpSendStep = when (decision.action) {
    FscpSendRetryAction.CLEAR_STORED -> FscpSendStep.Sent
    FscpSendRetryAction.RETRY_PERSISTED_WIRE -> {
        val wire = decision.wire
        if (wire != null && transportRetries < FSCP_SEND_MAX_TRANSPORT_RETRIES) {
            FscpSendStep.UploadExactWire(
                wire = wire,
                backoffMs = fscpTransportBackoffMs(transportRetries),
            )
        } else {
            FscpSendStep.Pending
        }
    }
    FscpSendRetryAction.REBUILD -> {
        val newMessageUuid = decision.newMessageUuid
        if (newMessageUuid != null && rebuilds < FSCP_SEND_MAX_REBUILDS) {
            FscpSendStep.Rebuild(newMessageUuid)
        } else {
            FscpSendStep.Failed(decision.code ?: "rebuild_limit")
        }
    }
    FscpSendRetryAction.FAIL -> FscpSendStep.Failed(decision.code ?: "failed")
}

/** Planner closed code: the recipient has no active v2 device in a primary epoch to encrypt for. */
const val FSCP_SEND_CODE_PEER_NO_KEYS: String = "fscp.v2.bundle:no-devices"

/**
 * UI copy key of a failed send: a peer without keys gets an actionable hint that names the cause,
 * every other failure keeps the retry copy.
 */
fun fscpSendFailureMessageKey(code: String?): String =
    if (code == FSCP_SEND_CODE_PEER_NO_KEYS) {
        "mobile.chat.send.peer_no_keys"
    } else {
        "mobile.chat.send.retry_failed"
    }

fun fscpSendUiState(step: FscpSendStep, messageUuid: String): FscpSendUiState = when (step) {
    is FscpSendStep.UploadExactWire -> FscpSendUiState.RetryWire(messageUuid)
    is FscpSendStep.Rebuild -> FscpSendUiState.Rebuild(messageUuid, step.newMessageUuid)
    FscpSendStep.Sent -> FscpSendUiState.Sent(messageUuid)
    FscpSendStep.Pending -> FscpSendUiState.Pending(messageUuid)
    is FscpSendStep.Failed -> FscpSendUiState.Failed(
        messageUuid = messageUuid,
        code = step.code,
        messageKey = "mobile.chat.send.retry_failed",
    )
}

fun fscpSendUiStateFromRetry(
    dto: FscpV2SendRetryDto,
    transportRetries: Int = 0,
    rebuilds: Int = 0,
): FscpSendUiState {
    val decision = fscpSendRetryDecision(dto)
    return fscpSendUiState(fscpSendStep(decision, transportRetries, rebuilds), decision.messageUuid)
}

// ---------------------------------------------------------------------------
// Device approval state machine + enrollment guard
// ---------------------------------------------------------------------------

/** Fail-closed mirror of `DeviceApproveApproverStatusV2`: only an active device may approve. */
fun fscpApproverCanSign(status: FscpV2DeviceApproverStatus): Boolean =
    status == FscpV2DeviceApproverStatus.Active

fun fscpDeviceApprovalNext(
    current: FscpDeviceApprovalUiState,
    event: FscpDeviceApprovalEvent,
): FscpDeviceApprovalUiState = when (event) {
    FscpDeviceApprovalEvent.REQUESTED -> FscpDeviceApprovalUiState.Pending
    FscpDeviceApprovalEvent.APPROVAL_STARTED -> FscpDeviceApprovalUiState.Approving
    FscpDeviceApprovalEvent.SIGNED -> FscpDeviceApprovalUiState.Approved
    FscpDeviceApprovalEvent.FAILED -> FscpDeviceApprovalUiState.Error()
    FscpDeviceApprovalEvent.RESET -> FscpDeviceApprovalUiState.Idle
}

// ---------------------------------------------------------------------------
// Thread blocked guidance (RN [conversationUuid].tsx)
// ---------------------------------------------------------------------------

/** RN `isThreadLocked` over the controller view state. */
fun fscpThreadLocked(state: FscpUiState, isGroupChat: Boolean = false): Boolean {
    if (isGroupChat) {
        // Groups keep the legacy rule: only a v1 READY status unlocks them.
        return state.status != FscpBootstrapStatus.READY
    }
    // A DM unlocks exactly when device encryption is ready: an authoritative non-active v2
    // verdict (PasswordRequired/Pending/…) defers over a stale legacy READY.
    return !fscpEncryptionReady(state)
}

fun fscpThreadBlockedTextKey(state: FscpUiState, isGroupChat: Boolean = false): String? {
    // While the check runs the thread stays locked for compose but claims nothing; a check that
    // failed names the failure instead of asking for a password.
    when (state.initialCheck) {
        FscpInitialCheck.CHECKING -> return null
        FscpInitialCheck.FAILED -> return "mobile.chat.unlock.network_error"
        FscpInitialCheck.NO_USER -> return "mobile.chat.unlock.no_user"
        FscpInitialCheck.SETTLED -> Unit
    }
    if (!fscpThreadLocked(state, isGroupChat)) return null
    if (fscpBackupUnreadable(state)) return "mobile.chat.unlock.backup_unreadable"
    if (fscpProvisioningOwnsEncryption(state.provisioning)) {
        return when (state.provisioning) {
            FscpProvisioningState.NeedsBootstrap -> "mobile.chat.fscp.blocked_needs_bootstrap"
            FscpProvisioningState.Pending -> "mobile.chat.fscp.blocked_pending"
            FscpProvisioningState.PasswordRequired -> "mobile.chat.fscp.blocked_password_required"
            else -> "mobile.chat.encryption.locked_hint"
        }
    }
    return when (state.status) {
        FscpBootstrapStatus.BACKUP_NOT_FOUND -> "mobile.chat.fscp.blocked_backup_not_found"
        FscpBootstrapStatus.KEY_MISMATCH -> "mobile.chat.fscp.blocked_key_mismatch"
        else -> "mobile.chat.encryption.locked_hint"
    }
}

fun fscpDecryptFailHintKey(state: FscpUiState): String =
    if (fscpProvisioningOwnsEncryption(state.provisioning)) {
        "mobile.messages.decrypt_failed"
    } else {
        "mobile.chat.fscp.blocked_decrypt_fail"
    }
