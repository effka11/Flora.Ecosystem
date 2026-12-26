package social.flora.ffi

import kotlinx.serialization.json.Json
import social.flora.ffi.contracts.FscpBootstrapEventDto
import social.flora.ffi.contracts.FscpEpochEventDto
import social.flora.ffi.contracts.FscpMaterialEventDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2D2dEnvelopeBuiltDto
import social.flora.ffi.contracts.FscpV2D2dTargetPreparedDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceProofDto
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SessionDto

/**
 * Typed view over the FSCP events the core publishes on the FFI frame stream
 * (`ffi_abi.md` §2; event kinds 7..24). Every payload is a generated bridge DTO —
 * no token, private key, passphrase or plaintext crosses this surface.
 */
sealed interface FscpEvent {
    data class Bootstrap(val event: FscpBootstrapEventDto) : FscpEvent

    data class Epoch(val event: FscpEpochEventDto) : FscpEvent

    data class Material(val event: FscpMaterialEventDto) : FscpEvent

    data class V2MaterialState(val event: FscpV2MaterialStateDto) : FscpEvent

    data class V2Session(val event: FscpV2SessionDto) : FscpEvent

    data class V2Sent(val event: FscpV2SentDto) : FscpEvent

    data class V2Received(val event: FscpV2ReceivedDto) : FscpEvent

    data class V2DeviceBundles(val event: FscpV2DeviceBundlesDto) : FscpEvent

    data class V2SafetyNumber(val event: FscpV2SafetyNumberDto) : FscpEvent

    data class V2SendRetry(val event: FscpV2SendRetryDto) : FscpEvent

    data class V2DeviceApproval(val event: FscpV2DeviceApprovalDto) : FscpEvent

    data class V2ReceivedPreview(val event: FscpV2ReceivedDto) : FscpEvent

    data class V2D2dApplied(val event: FscpV2D2dAppliedDto) : FscpEvent

    data class V2BootstrapOutcome(val event: FscpV2BootstrapOutcomeDto) : FscpEvent

    data class V2D2dTargetPrepared(val event: FscpV2D2dTargetPreparedDto) : FscpEvent

    data class V2D2dEnvelopeBuilt(val event: FscpV2D2dEnvelopeBuiltDto) : FscpEvent

    data class V2BackupOutcome(val event: FscpV2BackupOutcomeDto) : FscpEvent

    data class V2DeviceProof(val event: FscpV2DeviceProofDto) : FscpEvent
}

/**
 * Outcome of one FSCP command.
 *
 * [Completed] carries the typed task-free result event (the `command.completed` envelope
 * always accepts it); [Rejected] means the host or core refused the command before a typed
 * result arrived, including `FFI_HOST_ERROR`, `FFI_FSCP_ERROR` and the D54
 * `FFI_FSCP_IDENTITY_REBIND` refusal.
 */
sealed interface FscpOutcome<out T> {
    data class Completed<T>(val value: T) : FscpOutcome<T>

    data class Rejected(val errorCode: Int?, val error: String?) : FscpOutcome<Nothing>

    data object Cancelled : FscpOutcome<Nothing>

    data object Unavailable : FscpOutcome<Nothing>

    data object TimedOut : FscpOutcome<Nothing>
}

/** Decodes one FSCP event frame; returns `null` for kinds outside the FSCP event set. */
internal fun decodeFscpEvent(frame: FfiFrame, json: Json): FscpEvent? = when (frame.kind) {
    FfiAbi.EVENT_FSCP_BOOTSTRAP -> FscpEvent.Bootstrap(
        json.decodeFromString(FscpBootstrapEventDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_EPOCH -> FscpEvent.Epoch(
        json.decodeFromString(FscpEpochEventDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_MATERIAL -> FscpEvent.Material(
        json.decodeFromString(FscpMaterialEventDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE -> FscpEvent.V2MaterialState(
        json.decodeFromString(FscpV2MaterialStateDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_SESSION -> FscpEvent.V2Session(
        json.decodeFromString(FscpV2SessionDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_SENT -> FscpEvent.V2Sent(
        json.decodeFromString(FscpV2SentDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_RECEIVED -> FscpEvent.V2Received(
        json.decodeFromString(FscpV2ReceivedDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_BUNDLES -> FscpEvent.V2DeviceBundles(
        json.decodeFromString(FscpV2DeviceBundlesDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER -> FscpEvent.V2SafetyNumber(
        json.decodeFromString(FscpV2SafetyNumberDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_SEND_RETRY -> FscpEvent.V2SendRetry(
        json.decodeFromString(FscpV2SendRetryDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL -> FscpEvent.V2DeviceApproval(
        json.decodeFromString(FscpV2DeviceApprovalDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW -> FscpEvent.V2ReceivedPreview(
        json.decodeFromString(FscpV2ReceivedDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_D2D_APPLIED -> FscpEvent.V2D2dApplied(
        json.decodeFromString(FscpV2D2dAppliedDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME -> FscpEvent.V2BootstrapOutcome(
        json.decodeFromString(FscpV2BootstrapOutcomeDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED -> FscpEvent.V2D2dTargetPrepared(
        json.decodeFromString(FscpV2D2dTargetPreparedDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT -> FscpEvent.V2D2dEnvelopeBuilt(
        json.decodeFromString(FscpV2D2dEnvelopeBuiltDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME -> FscpEvent.V2BackupOutcome(
        json.decodeFromString(FscpV2BackupOutcomeDto.serializer(), frame.payload),
    )
    FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF -> FscpEvent.V2DeviceProof(
        json.decodeFromString(FscpV2DeviceProofDto.serializer(), frame.payload),
    )
    else -> null
}
