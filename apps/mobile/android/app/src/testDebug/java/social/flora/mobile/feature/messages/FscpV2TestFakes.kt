package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest

internal fun fscpV2TestUuid(n: Int): String =
    "00000000-0000-4000-8000-" + n.toString().padStart(12, '0')

internal fun fscpV2TestUuidSequence(start: Int = 1): () -> String {
    var counter = start
    return { fscpV2TestUuid(++counter) }
}

internal fun fscpV2PendingBundleJson(
    owner: String,
    device: String,
    epoch: String,
    revision: Int = 1,
    withAccountIdentity: Boolean = false,
): JsonObject = buildJsonObject {
    put("userUuid", owner)
    put("deviceUuid", device)
    put("keyEpochId", epoch)
    put("deviceKeyId", "device-key-id")
    put("bundleRevision", revision)
    if (withAccountIdentity) {
        putJsonObject("accountIdentity") {
            put("ed25519PublicKeyBase64Url", "ed")
            put("mlDsa65PublicKeyBase64Url", "ml")
        }
    }
}

internal fun fscpV2ActiveBundleJson(
    owner: String,
    device: String,
    epoch: String,
    revision: Int = 1,
    withIdentitySignature: Boolean = true,
): JsonObject = buildJsonObject {
    put("userUuid", owner)
    put("deviceUuid", device)
    put("keyEpochId", epoch)
    put("deviceKeyId", "device-key-id")
    put("bundleRevision", revision)
    putJsonObject("accountIdentity") {
        put("ed25519PublicKeyBase64Url", "ed")
        put("mlDsa65PublicKeyBase64Url", "ml")
        if (withIdentitySignature) {
            putJsonObject("signature") {
                put("ed25519Base64Url", "sig-ed")
                put("mlDsa65Base64Url", "sig-ml")
            }
        }
    }
}

internal data class FscpV2PutCall(
    val keyEpochId: String,
    val deviceUuid: String,
    val bundle: JsonObject,
)

/** In-memory HTTP port of the provisioning choreographer for unit tests. */
internal class FakeFscpV2Api : FscpV2Api {
    val calls = mutableListOf<String>()
    val putBundles = mutableListOf<FscpV2PutCall>()
    val deviceListRequests = mutableListOf<String>()
    val deviceBundleRequests = mutableListOf<Pair<String, String>>()
    val publishedBundleRequests = mutableListOf<Pair<String, String>>()
    val recoveryRequests = mutableListOf<Pair<String, String>>()
    val leaseRequests = mutableListOf<FscpV2PreKeyLeaseRequest>()

    var deviceListResult: FscpV2DeviceListRead =
        FscpV2DeviceListRead.Ok(primaryKeyEpochId = null, devices = emptyList())
    var deviceBundleResult: FscpV2DeviceBundleRead = FscpV2DeviceBundleRead.NotFound
    var publishedBundleResult: FscpV2PublishedBundleRead =
        FscpV2PublishedBundleRead.Failed(404, "unconfigured")
    var putBundleResult: FscpV2PutResult = FscpV2PutResult.Ok
    var recoveryEnvelopeResult: FscpV2RecoveryEnvelopeRead = FscpV2RecoveryEnvelopeRead.NotFound
    var approvalResult: FscpV2ApprovalRead = FscpV2ApprovalRead.Ok
    var requireApproval: Boolean = false
    var leaseResult: FscpV2PreKeyLeaseResult = FscpV2PreKeyLeaseResult.Failed(404, "unconfigured")

    var deviceListHandler: (suspend (String) -> FscpV2DeviceListRead)? = null
    var deviceBundleHandler: (suspend (String, String) -> FscpV2DeviceBundleRead)? = null
    var publishedBundleHandler: (suspend (String, String) -> FscpV2PublishedBundleRead)? = null
    var putBundleHandler: (suspend (String, String, JsonObject) -> FscpV2PutResult)? = null
    var recoveryEnvelopeHandler: (suspend (String, String) -> FscpV2RecoveryEnvelopeRead)? = null
    var leaseHandler: (suspend (FscpV2PreKeyLeaseRequest) -> FscpV2PreKeyLeaseResult)? = null

    override suspend fun deviceList(ownerUserUuid: String): FscpV2DeviceListRead {
        calls += "deviceList"
        deviceListRequests += ownerUserUuid
        return deviceListHandler?.invoke(ownerUserUuid) ?: deviceListResult
    }

    override suspend fun deviceBundle(
        keyEpochId: String,
        deviceUuid: String,
    ): FscpV2DeviceBundleRead {
        calls += "deviceBundle"
        deviceBundleRequests += keyEpochId to deviceUuid
        return deviceBundleHandler?.invoke(keyEpochId, deviceUuid) ?: deviceBundleResult
    }

    override suspend fun publishedDeviceBundle(
        userUuid: String,
        deviceUuid: String,
    ): FscpV2PublishedBundleRead {
        calls += "publishedDeviceBundle"
        publishedBundleRequests += userUuid to deviceUuid
        return publishedBundleHandler?.invoke(userUuid, deviceUuid) ?: publishedBundleResult
    }

    override suspend fun putBundle(
        keyEpochId: String,
        deviceUuid: String,
        bundle: JsonObject,
    ): FscpV2PutResult {
        calls += "putBundle"
        putBundles += FscpV2PutCall(keyEpochId, deviceUuid, bundle)
        return putBundleHandler?.invoke(keyEpochId, deviceUuid, bundle) ?: putBundleResult
    }

    override suspend fun recoveryEnvelope(
        keyEpochId: String,
        deviceUuid: String,
    ): FscpV2RecoveryEnvelopeRead {
        calls += "recoveryEnvelope"
        recoveryRequests += keyEpochId to deviceUuid
        return recoveryEnvelopeHandler?.invoke(keyEpochId, deviceUuid)
            ?: recoveryEnvelopeResult
    }

    override suspend fun approvalRecord(deviceUuid: String): FscpV2ApprovalRead {
        calls += "approvalRecord"
        return approvalResult
    }

    override suspend fun requireNewDeviceApproval(ownerUserUuid: String): Boolean {
        calls += "requireApproval"
        return requireApproval
    }

    override suspend fun leasePreKey(request: FscpV2PreKeyLeaseRequest): FscpV2PreKeyLeaseResult {
        calls += "leasePreKey"
        leaseRequests += request
        return leaseHandler?.invoke(request) ?: leaseResult
    }
}

/** In-memory FFI command port of the provisioning choreographer for unit tests. */
internal class FakeFscpV2Commands : FscpV2ProvisioningCommands {
    val order = mutableListOf<String>()
    val bundlesQueue = ArrayDeque<FscpOutcome<FscpV2DeviceBundlesDto>>()
    var bundlesResult: FscpOutcome<FscpV2DeviceBundlesDto> =
        FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "device material")
    var materialEnsureResult: FscpOutcome<FscpV2MaterialStateDto> = FscpOutcome.Unavailable
    var restoreResult: FscpOutcome<FscpV2BackupOutcomeDto> = FscpOutcome.Unavailable
    var bootstrapResult: FscpOutcome<FscpV2BootstrapOutcomeDto> = FscpOutcome.Unavailable
    var applyD2dResult: FscpOutcome<FscpV2D2dAppliedDto> = FscpOutcome.Unavailable

    val bundlesRequests = mutableListOf<FscpV2DeviceBundlesRequest>()
    val materialEnsureRequests = mutableListOf<FscpV2MaterialEnsureRequest>()
    val restoreRequests = mutableListOf<FscpV2RestoreKeyBackupRequest>()
    val bootstrapRequests = mutableListOf<FscpV2BootstrapEpochRequest>()
    val bootstrapPasswordRequests = mutableListOf<FscpV2BootstrapEpochWithPasswordRequest>()
    val applyD2dRequests = mutableListOf<FscpV2ApplyD2dEnvelopeRequest>()

    override suspend fun deviceBundles(
        request: FscpV2DeviceBundlesRequest,
    ): FscpOutcome<FscpV2DeviceBundlesDto> {
        order += "deviceBundles"
        bundlesRequests += request
        return bundlesQueue.removeFirstOrNull() ?: bundlesResult
    }

    override suspend fun materialEnsure(
        request: FscpV2MaterialEnsureRequest,
    ): FscpOutcome<FscpV2MaterialStateDto> {
        order += "materialEnsure"
        materialEnsureRequests += request
        return materialEnsureResult
    }

    override suspend fun restoreKeyBackup(
        request: FscpV2RestoreKeyBackupRequest,
    ): FscpOutcome<FscpV2BackupOutcomeDto> {
        order += "restoreKeyBackup"
        restoreRequests += request
        return restoreResult
    }

    override suspend fun bootstrapEpoch(
        request: FscpV2BootstrapEpochRequest,
    ): FscpOutcome<FscpV2BootstrapOutcomeDto> {
        order += "bootstrapEpoch"
        bootstrapRequests += request
        return bootstrapResult
    }

    override suspend fun bootstrapEpochWithPassword(
        request: FscpV2BootstrapEpochWithPasswordRequest,
    ): FscpOutcome<FscpV2BootstrapOutcomeDto> {
        order += "bootstrapEpochWithPassword"
        bootstrapPasswordRequests += request
        return bootstrapResult
    }

    override suspend fun applyD2dEnvelope(
        request: FscpV2ApplyD2dEnvelopeRequest,
    ): FscpOutcome<FscpV2D2dAppliedDto> {
        order += "applyD2dEnvelope"
        applyD2dRequests += request
        return applyD2dResult
    }
}

internal fun fscpV2BundlesDto(
    pending: JsonObject = buildJsonObject {},
    active: JsonObject = buildJsonObject {},
): FscpV2DeviceBundlesDto = FscpV2DeviceBundlesDto(
    requestId = 1L,
    pendingBundle = pending,
    activeBundle = active,
)

internal fun fscpV2MaterialState(
    owner: String,
    device: String,
    epoch: String,
    hasMaterial: Boolean = true,
): FscpV2MaterialStateDto = FscpV2MaterialStateDto(
    requestId = 1L,
    ownerUserUuid = owner,
    deviceUuid = device,
    keyEpochId = epoch,
    deviceKeyId = "device-key-id",
    hasMaterial = hasMaterial,
)
