package social.flora.mobile.feature.messages

import androidx.compose.runtime.Immutable
import social.flora.mobile.media.FscpMediaEncryption

/** Closed FSCP bootstrap statuses (mirror of `BridgeFscpBootstrapStatus` wire values). */
enum class FscpBootstrapStatus(val wire: String) {
    READY("ready"),
    NOT_INITIALIZED("not_initialized"),
    NEEDS_RESTORE("needs_restore"),
    WRONG_PASSWORD("wrong_password"),
    BACKUP_NOT_FOUND("backup_not_found"),
    KEY_MISMATCH("key_mismatch"),
    ORPHAN_LOCAL_PROFILE("orphan_local_profile"),
    REGISTRATION_PENDING("registration_pending"),
    TRANSIENT_ERROR("transient_error"),
    ;

    companion object {
        fun fromWire(value: String?): FscpBootstrapStatus {
            val wire = value?.trim().orEmpty()
            return entries.firstOrNull { it.wire == wire } ?: NEEDS_RESTORE
        }
    }
}

/** Action attached to a list/thread banner; the screen maps it to the controller call. */
enum class FscpBannerAction(val labelKey: String) {
    ENTER_PASSWORD("mobile.messages.fscp.action_enter_password"),
    PUBLISH("mobile.messages.fscp.action_publish"),
    RETRY("mobile.messages.fscp.action_retry"),
    CHECK("mobile.messages.fscp.action_check"),
}

/** Banner row copy resolved by the pure logic. */
@Immutable
data class FscpBannerUi(
    val textKey: String,
    val action: FscpBannerAction? = null,
)

/** Server lifecycle verdict of the v2 device provisioning (`V2DeviceProvisioningResult`). */
sealed interface FscpProvisioningState {
    data object Unknown : FscpProvisioningState

    data object Unavailable : FscpProvisioningState

    data object AlreadyActive : FscpProvisioningState

    data object Pending : FscpProvisioningState

    data object Active : FscpProvisioningState

    data object NeedsBootstrap : FscpProvisioningState

    data object PasswordRequired : FscpProvisioningState

    data class Failed(val stage: String, val code: String?) : FscpProvisioningState

    /** Verdicts that prove the account lives on the v2 path and own its encryption. */
    val ownsEncryption: Boolean
        get() = this == NeedsBootstrap ||
            this == Pending ||
            this == Active ||
            this == AlreadyActive ||
            this == PasswordRequired
}

/** Unlock-sheet state machine (idle / submitting / error / success). */
sealed interface FscpUnlockUiState {
    data object Idle : FscpUnlockUiState

    data object Submitting : FscpUnlockUiState

    data class Error(
        val messageKey: String,
        val retryable: Boolean = true,
    ) : FscpUnlockUiState

    data object Success : FscpUnlockUiState
}

/** Outcome of `fscp.v2.restoreKeyBackup` / `fscp.v2.rotateKeyBackupPassphrase` / bootstrap. */
sealed interface FscpBackupUiState {
    data object Idle : FscpBackupUiState

    data object Restoring : FscpBackupUiState

    data class Restored(val epochsApplied: Long?) : FscpBackupUiState

    data class Rotated(val backupRevision: Long?) : FscpBackupUiState

    data object Missing : FscpBackupUiState

    data class Rejected(
        val code: String?,
        val messageKey: String,
    ) : FscpBackupUiState
}

/** Closed UI outcome of `fscp.v2.bootstrapEpoch*` commands. */
sealed interface FscpBootstrapOutcomeUi {
    data class Bootstrapped(val newKeyEpochId: String?) : FscpBootstrapOutcomeUi

    data class Rejected(
        val code: String?,
        val messageKey: String,
    ) : FscpBootstrapOutcomeUi
}

/** D54 receive identity verdict as the warning queue sees it. */
enum class FscpIdentityVerdict { BOUND, FIRST_CONTACT, REBIND }

enum class FscpIdentityWarningKind { FIRST_CONTACT, REBIND }

/** One process-local identity warning shown by the thread banner. */
@Immutable
data class FscpIdentityWarning(
    val peerUserUuid: String,
    val senderDeviceUuid: String,
    val kind: FscpIdentityWarningKind,
    val peerDisplayName: String = "",
)

/** Sender facts decoded from the top-level `fscp2:` envelope JSON. */
@Immutable
data class FscpWireSenderFacts(
    val senderUserUuid: String,
    val senderDeviceUuid: String,
)

/** Closed status-only view of the preview path; decrypted text never enters [FscpUiState]. */
enum class FscpPreviewStatus { PASSTHROUGH, DECRYPTING, READY, UNAVAILABLE, FAILED, OWN_OTHER_DEVICE }

/** Preview / list-row decrypt status of one wire. */
sealed interface FscpPreviewUiState {
    /** Content is plain or not FSCP-encrypted; keep existing texts. */
    data object Passthrough : FscpPreviewUiState

    data object Decrypting : FscpPreviewUiState

    data class Ready(val text: String) : FscpPreviewUiState

    /** Decrypted content with images and no text block (list preview uses a photo label). */
    data object Media : FscpPreviewUiState

    /** Decrypted content with a voice block and no text/image (list preview uses a voice label). */
    data object Voice : FscpPreviewUiState

    data object Unavailable : FscpPreviewUiState

    data object Failed : FscpPreviewUiState

    data object OwnOtherDevice : FscpPreviewUiState

    /** `null` for content states that need no FSCP-owned placeholder. */
    val placeholderKey: String?
        get() = when (this) {
            Decrypting -> "mobile.messages.decrypting"
            Media -> "mobile.common.photo"
            Voice -> "mobile.chat.composer.voice"
            Unavailable -> "mobile.chat.decrypt_unavailable"
            Failed -> "mobile.messages.decrypt_failed"
            OwnOtherDevice -> "mobile.chat.message.own_other_device"
            is Ready, Passthrough -> null
        }

    /** Status carried by [FscpUiState] without the decrypted preview text. */
    val flowStatus: FscpPreviewStatus
        get() = when (this) {
            Passthrough -> FscpPreviewStatus.PASSTHROUGH
            Decrypting -> FscpPreviewStatus.DECRYPTING
            is Ready, Media, Voice -> FscpPreviewStatus.READY
            Unavailable -> FscpPreviewStatus.UNAVAILABLE
            Failed -> FscpPreviewStatus.FAILED
            OwnOtherDevice -> FscpPreviewStatus.OWN_OTHER_DEVICE
        }
}

/** Observed outcome of one persisted-wire transport attempt (`FscpV2SendAttemptOutcome`). */
enum class FscpSendAttemptOutcome { ACKED, TRANSPORT_FAILURE, RECIPIENTS_INCOMPLETE, MESSAGE_UUID_CONFLICT, REJECTED }

/** Kernel retry decision (`FscpV2SendRetryAction`). */
enum class FscpSendRetryAction { CLEAR_STORED, RETRY_PERSISTED_WIRE, REBUILD, FAIL }

/** One exact-wire retry decision; `wire` stays inside the controller, never in UI state. */
@Immutable
data class FscpSendRetryDecision(
    val action: FscpSendRetryAction,
    val code: String?,
    val messageUuid: String,
    val newMessageUuid: String?,
    val wire: String?,
)

/** UI-safe outgoing send state of the thread. */
sealed interface FscpSendUiState {
    data object Idle : FscpSendUiState

    data class Sending(val messageUuid: String) : FscpSendUiState

    data class Sent(val messageUuid: String) : FscpSendUiState

    data class Pending(val messageUuid: String) : FscpSendUiState

    data class RetryWire(val messageUuid: String) : FscpSendUiState

    data class Rebuild(
        val messageUuid: String,
        val newMessageUuid: String,
    ) : FscpSendUiState

    data class Failed(
        val messageUuid: String?,
        val code: String?,
        val messageKey: String = "mobile.chat.send.retry_failed",
    ) : FscpSendUiState
}

/** Next transport step derived from the kernel retry decision and the local budgets. */
sealed interface FscpSendStep {
    data class UploadExactWire(
        val wire: String,
        val backoffMs: Long,
    ) : FscpSendStep

    data class Rebuild(val newMessageUuid: String) : FscpSendStep

    data object Sent : FscpSendStep

    data object Pending : FscpSendStep

    data class Failed(val code: String?) : FscpSendStep
}

/** Device approval state machine (pending/approving/approved/error). */
sealed interface FscpDeviceApprovalUiState {
    data object Idle : FscpDeviceApprovalUiState

    data object Pending : FscpDeviceApprovalUiState

    data object Approving : FscpDeviceApprovalUiState

    data object Approved : FscpDeviceApprovalUiState

    data class Error(
        val messageKey: String = "mobile.common.try_again",
        val code: String? = null,
    ) : FscpDeviceApprovalUiState
}

enum class FscpDeviceApprovalEvent {
    REQUESTED,
    APPROVAL_STARTED,
    SIGNED,
    FAILED,
    RESET,
}

/** One decrypted image block of an FSCP message plaintext. */
@Immutable
data class FscpPlaintextImage(
    val assetUuid: String,
    val contentType: String,
    val encryption: FscpMediaEncryption,
)

/** One decrypted voice block of an FSCP message plaintext. */
@Immutable
data class FscpPlaintextVoice(
    val assetUuid: String,
    val contentType: String,
    val encryption: FscpMediaEncryption,
    val durationMs: Long = 0L,
    val waveform: List<Float> = emptyList(),
)

/** Verdict of one inbound v2 wire for the thread UI; plaintext never enters state. */
sealed interface FscpReceiveUiOutcome {
    data class Opened(
        val text: String?,
        val senderUserUuid: String?,
        val senderDeviceUuid: String?,
        val images: List<FscpPlaintextImage> = emptyList(),
        val voices: List<FscpPlaintextVoice> = emptyList(),
    ) : FscpReceiveUiOutcome

    data object Dropped : FscpReceiveUiOutcome

    data object Rebind : FscpReceiveUiOutcome

    data object Failed : FscpReceiveUiOutcome

    data object Unavailable : FscpReceiveUiOutcome

    /**
     * A legacy `fscp1:` wire that a v2 device cannot open and the account history does not hold:
     * permanently unreadable, rendered without an error placeholder and never retried.
     */
    data object Unreadable : FscpReceiveUiOutcome
}

/**
 * Initial readiness check of a live controller: [CHECKING] from the first frame through the initial
 * refresh, so no keys prompt appears before the first verdict. Fixtures and explicitly constructed
 * states default to [SETTLED] and keep the previous banner/lock rules.
 */
enum class FscpInitialCheck {
    /** A verdict landed: regular banner and lock rules apply. */
    SETTLED,

    /** Initial refresh in flight: no banner, no blocked copy, no auto unlock, never ready. */
    CHECKING,

    /** No verdict yet (live v2 unanswered, gateway/host/timeout/cancel): retry guidance. */
    FAILED,

    /** No authenticated owner: no keys prompt and no retry storm. */
    NO_USER,
}

/** Process state exposed by [FscpController]; never carries passwords, keys or plaintext. */
@Immutable
data class FscpUiState(
    val fixtureMode: Boolean = false,
    val initialCheck: FscpInitialCheck = FscpInitialCheck.SETTLED,
    val status: FscpBootstrapStatus = FscpBootstrapStatus.NEEDS_RESTORE,
    val provisioning: FscpProvisioningState = FscpProvisioningState.Unavailable,
    val unlock: FscpUnlockUiState = FscpUnlockUiState.Idle,
    val backup: FscpBackupUiState = FscpBackupUiState.Idle,
    val safety: ThreadSafetyViewState = ThreadSafetyViewState.Idle,
    val identityWarnings: List<FscpIdentityWarning> = emptyList(),
    val deviceApproval: FscpDeviceApprovalUiState = FscpDeviceApprovalUiState.Idle,
    val preview: FscpPreviewStatus = FscpPreviewStatus.PASSTHROUGH,
    val send: FscpSendUiState = FscpSendUiState.Idle,
)

/** Deterministic fixture scenarios of the messages surfaces (never touch FFI/network). */
enum class FscpFixtureScenario {
    DEFAULT,
    LIST_BANNER,
    LIST_UNLOCK,
    THREAD_IDENTITY_WARNING,
    THREAD_SAFETY_VERIFIED,
    THREAD_STATES,
}

const val FSCP_FIXTURE_OWNER_USER_UUID: String = "00000000-0000-4000-8000-000000000599"
const val FSCP_FIXTURE_DEVICE_UUID: String = "00000000-0000-4000-8000-000000000591"
const val FSCP_IDENTITY_WARNING_LIMIT: Int = 20
const val FSCP_IDENTITY_WARNING_SHOWN_MAX: Int = 2
const val FSCP_SEND_MAX_TRANSPORT_RETRIES: Int = 2
const val FSCP_SEND_MAX_REBUILDS: Int = 2
const val FSCP_SEND_TRANSPORT_BACKOFF_MS: Long = 300L
const val FSCP_PREVIEW_MAX_TEXT_LENGTH: Int = 80
