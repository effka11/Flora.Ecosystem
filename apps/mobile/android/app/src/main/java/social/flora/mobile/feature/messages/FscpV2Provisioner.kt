package social.flora.mobile.feature.messages

import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonObject
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapFlowState
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest

/** One-time pre-key ids a pending enrollment generates; material and bundle share the pool. */
internal const val FSCP_V2_ENROLLMENT_OPK_COUNT: Int = 16

/** Server codes that map to a named enrollment/activation outcome instead of a generic refusal. */
internal const val FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT: String =
    "messaging.e2e.devices.bundle_revision_conflict"
internal const val FSCP_V2_CODE_NOT_ALLOWED_IN_ACCOUNT_STATE: String =
    "messaging.e2e.devices.not_allowed_in_current_account_state"
internal const val FSCP_V2_CODE_APPROVAL_NOT_FOUND: String =
    "messaging.e2e.devices.approval_not_found"

/** Narrow FFI command seam the v2 provisioning choreographer drives. */
internal interface FscpV2ProvisioningCommands {
    suspend fun deviceBundles(request: FscpV2DeviceBundlesRequest): FscpOutcome<FscpV2DeviceBundlesDto>

    suspend fun materialEnsure(request: FscpV2MaterialEnsureRequest): FscpOutcome<FscpV2MaterialStateDto>

    suspend fun restoreKeyBackup(request: FscpV2RestoreKeyBackupRequest): FscpOutcome<FscpV2BackupOutcomeDto>

    suspend fun bootstrapEpoch(request: FscpV2BootstrapEpochRequest): FscpOutcome<FscpV2BootstrapOutcomeDto>

    suspend fun bootstrapEpochWithPassword(
        request: FscpV2BootstrapEpochWithPasswordRequest,
    ): FscpOutcome<FscpV2BootstrapOutcomeDto>

    suspend fun applyD2dEnvelope(
        request: FscpV2ApplyD2dEnvelopeRequest,
    ): FscpOutcome<FscpV2D2dAppliedDto>
}

/**
 * Kotlin port of the RN v2 device-provisioning choreographer
 * (`apps/mobile/lib/fscp/v2_device_provisioning_core.ts` + `v2_device_host.ts` +
 * `v2_device_bootstrap.ts`).
 *
 * Drives one installation through the v2 device lifecycle: probe local material, check the
 * server primary epoch and published bundle, enroll a pending bundle when the server does not
 * know this device, then follow the account new-device approval policy (when approval is off,
 * restore the server key backup with the in-memory account password and publish the active
 * bundle directly; when approval is on, apply the D2D recovery envelope and publish the active
 * bundle after approval). Every outcome is a closed [FscpProvisioningState]; nothing logs
 * secrets and one attempt per owner is serialized process-wide to keep parallel screens from
 * racing each other's PUTs.
 *
 * [onVerifiedDevice] receives the local device id once a restored installation's own id is proved
 * against the trusted local material and the server record; without it a local id that differs
 * from the installation id stays a refusal.
 */
internal class FscpV2Provisioner(
    private val commands: FscpV2ProvisioningCommands,
    private val api: FscpV2Api,
    private val deviceUuidProvider: () -> String,
    private val passwordProvider: (String) -> String? = { FscpV2AccountPasswordStore.shared.peek(it) },
    private val newUuid: () -> String = { UUID.randomUUID().toString() },
    private val nowIso: () -> String = ::fscpV2NowIso,
    private val historyBackup: FscpV2HistoryBackupSession? = null,
    private val onVerifiedDevice: ((String, String) -> Unit)? = null,
) {
    private val restoredKeyBackupLock = Any()
    private val restoredKeyBackupOwners = mutableSetOf<String>()

    /** Clears owners whose key backup was already restored by this process instance. */
    fun resetRestoredKeyBackupOwners() {
        synchronized(restoredKeyBackupLock) { restoredKeyBackupOwners.clear() }
    }

    private fun isRestoredKeyBackup(owner: String): Boolean =
        synchronized(restoredKeyBackupLock) { normalizeFscpV2Id(owner) in restoredKeyBackupOwners }

    private fun markRestoredKeyBackup(owner: String) {
        synchronized(restoredKeyBackupLock) { restoredKeyBackupOwners.add(normalizeFscpV2Id(owner)) }
    }

    /**
     * Runs one provisioning pass for [ownerUserUuid].
     *
     * [restorePassword] is a restore-only password typed into the unlock sheet: it backs this
     * call's explicit backup restore and is never persisted and never replaces the login-proven
     * handoff, so a rejected manual retry cannot reach the next automatic pass and cannot create
     * a first epoch (bootstrap reads only the confirmed login provider).
     *
     * History runs exactly once per pass, in the tail outside the owner mutex, and only an actual
     * restore+activation under [restorePassword] offers it as that call's fallback password.
     */
    suspend fun provision(
        ownerUserUuid: String,
        restorePassword: String? = null,
    ): FscpProvisioningState {
        val owner = ownerUserUuid.trim()
        if (owner.isEmpty()) return fscpFailed("params", null)
        val device = runCatching { deviceUuidProvider() }.getOrDefault("").trim()
        if (device.isEmpty()) return fscpFailed("params", null)
        val manualRestore = restorePassword?.takeIf { it.isNotBlank() }
        var restorePasswordProven = false
        val state = ownerMutex(owner).withLock {
            try {
                provisionLocked(owner, device, manualRestore) { restorePasswordProven = true }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                if (error is FscpV2TransportException) {
                    fscpFailed("network", "transport")
                } else {
                    fscpFailed("unexpected", null)
                }
            }
        }
        if (state == FscpProvisioningState.Active || state == FscpProvisioningState.AlreadyActive) {
            historyBackup?.requestSync(
                ownerUserUuid = owner,
                fallbackPassword = manualRestore.takeIf { restorePasswordProven },
            )
        }
        return state
    }

    private suspend fun provisionLocked(
        owner: String,
        device: String,
        restorePassword: String?,
        onRestorePasswordProven: () -> Unit,
    ): FscpProvisioningState {
        // Local material probe: a missing store/bundle is "no material", never a hard failure,
        // so enrollment can run for a device the server does not know yet.
        val bundles: FscpV2DeviceBundlesDto? = try {
            when (val outcome = commands.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
                is FscpOutcome.Completed -> outcome.value
                // An unanswered FFI probe is not proof of "no material": enrolling here would
                // mint or rework material on a transient failure. Surface a retryable failure.
                FscpOutcome.Unavailable,
                FscpOutcome.TimedOut,
                FscpOutcome.Cancelled,
                -> return fscpFailed("ffi", "unavailable")
                is FscpOutcome.Rejected -> null
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }

        var keyEpochId: String? = null
        // A restored installation keeps the sealed material of the device it came from while the
        // Kotlin store mints a fresh install id; [localDevice] is the id every later command uses.
        var localDevice = device
        if (bundles != null) {
            val primary = api.deviceList(owner)
            if (primary !is FscpV2DeviceListRead.Ok) {
                return fscpFailed("epoch", (primary as FscpV2DeviceListRead.Failed).code)
            }
            val primaryKeyEpochId = primary.primaryKeyEpochId
                ?: return bootstrap(owner, device)

            val pending = bundles.pendingBundle
            val pendingEpoch = pending.nonBlankString("keyEpochId")
                ?: return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)
            val pendingDevice = pending.nonBlankString("deviceUuid")
                ?: return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)
            if (normalizeFscpV2Id(pendingEpoch) != normalizeFscpV2Id(primaryKeyEpochId)) {
                return fscpFailed("material", "rekey-required")
            }

            var reconciledRead: FscpV2DeviceBundleRead? = null
            if (normalizeFscpV2Id(pendingDevice) != normalizeFscpV2Id(device)) {
                val verified = onVerifiedDevice
                    ?: return fscpFailed("material", "rekey-required")
                val canonicalDevice = canonicalFscpV2DeviceUuid(pendingDevice)
                    ?: return fscpFailed("material", "rekey-required")
                if (!validPendingBundle(pending, owner, canonicalDevice, primaryKeyEpochId)) {
                    return fscpFailed("material", "rekey-required")
                }
                val record = api.deviceBundle(primaryKeyEpochId, canonicalDevice)
                    as? FscpV2DeviceBundleRead.Found
                    ?: return fscpFailed("material", "rekey-required")
                if (record.status !in FSCP_V2_RECONCILABLE_STATUSES) {
                    return if (record.status == "revoked") {
                        fscpFailed("material", "revoked")
                    } else {
                        fscpFailed("material", "rekey-required")
                    }
                }
                if (!localDeviceMatchesServer(
                        server = record.bundle,
                        pending = pending,
                        active = bundles.activeBundle,
                        owner = owner,
                        device = canonicalDevice,
                        epoch = primaryKeyEpochId,
                        serverStatus = record.status,
                    )
                ) {
                    return fscpFailed("material", "rekey-required")
                }
                verified(owner, canonicalDevice)
                localDevice = canonicalDevice
                reconciledRead = record
            }

            when (val read = reconciledRead ?: api.deviceBundle(primaryKeyEpochId, localDevice)) {
                is FscpV2DeviceBundleRead.Failed -> return fscpFailed("enroll", read.code)
                FscpV2DeviceBundleRead.NotFound -> Unit
                is FscpV2DeviceBundleRead.Found -> when (read.status) {
                    "active" -> {
                        // An untrusted active device becomes trusted after approval; restore a
                        // backup best-effort here so history keys appear once the password exists.
                        // A successful restore is remembered process-wide so a fresh controller or
                        // an expired bootstrap cache does not repeat the expensive restore; a
                        // failed restore leaves the owner unmarked and retries on the next pass.
                        if (!isRestoredKeyBackup(owner)) {
                            val password = passwordProvider(owner)
                            if (!password.isNullOrBlank()) {
                                try {
                                    val restored = commands.restoreKeyBackup(
                                        FscpV2RestoreKeyBackupRequest(
                                            ownerUserUuid = owner,
                                            password = password,
                                            primaryKeyEpochId = primaryKeyEpochId,
                                        ),
                                    )
                                    if (restored is FscpOutcome.Completed &&
                                        restored.value.status == FscpV2BackupOutcomeStatus.Restored
                                    ) {
                                        markRestoredKeyBackup(owner)
                                    }
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (_: Exception) {
                                    // Still untrusted or backup missing: stay active without history keys.
                                }
                            }
                        }
                        return fscpProvisioningStateFor("already-active")
                    }
                    "revoked" -> return fscpFailed("material", "revoked")
                    else -> keyEpochId = primaryKeyEpochId
                }
            }
        }

        if (keyEpochId == null) {
            when (val enrolled = enrollThisDevice(owner, localDevice)) {
                FscpV2EnrollOutcome.NeedsBootstrap -> return bootstrap(owner, device)
                is FscpV2EnrollOutcome.Failed -> return fscpFailed("enroll", enrolled.code)
                FscpV2EnrollOutcome.Pending -> {
                    val enrolledBundles = try {
                        when (val outcome = commands.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
                            is FscpOutcome.Completed -> outcome.value
                            else -> return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)
                    }
                    val pending = enrolledBundles.pendingBundle
                    val pendingEpoch = pending.nonBlankString("keyEpochId")
                    val pendingDevice = pending.nonBlankString("deviceUuid")
                    if (pendingEpoch == null || pendingDevice == null ||
                        normalizeFscpV2Id(pendingDevice) != normalizeFscpV2Id(localDevice)
                    ) {
                        return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)
                    }
                    keyEpochId = pendingEpoch
                }
            }
        }
        val epoch = keyEpochId ?: return fscpFailed("material", FSCP_V2_PARSE_MALFORMED)

        val requireApproval = try {
            api.requireNewDeviceApproval(owner)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            true
        }
        if (!requireApproval) {
            return activateWithoutApproval(
                owner,
                localDevice,
                epoch,
                restorePassword,
                onRestorePasswordProven,
            )
        }
        return recoverThenActivate(owner, localDevice, epoch)
    }

    private suspend fun activateWithoutApproval(
        owner: String,
        device: String,
        epoch: String,
        restorePassword: String? = null,
        onRestorePasswordProven: () -> Unit = {},
    ): FscpProvisioningState {
        // A password from the unlock sheet is used for this restore only: it outranks a login
        // handoff that may predate a password change, and it stays inside this call.
        val password = restorePassword ?: passwordProvider(owner)
        if (password.isNullOrBlank()) return fscpProvisioningStateFor("password-required")
        val restored: FscpOutcome<FscpV2BackupOutcomeDto> = try {
            commands.restoreKeyBackup(
                FscpV2RestoreKeyBackupRequest(
                    ownerUserUuid = owner,
                    password = password,
                    primaryKeyEpochId = epoch,
                ),
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return fscpFailed("backup", null)
        }
        when (restored) {
            is FscpOutcome.Completed -> when (restored.value.status) {
                FscpV2BackupOutcomeStatus.Restored -> markRestoredKeyBackup(owner)
                FscpV2BackupOutcomeStatus.Missing -> return fscpFailed("backup", "missing")
                FscpV2BackupOutcomeStatus.Rejected -> return fscpFailed(
                    "backup",
                    fscpBackupCodeName(restored.value.code) ?: "unknown",
                )
                FscpV2BackupOutcomeStatus.Rotated -> return fscpFailed("backup", null)
            }
            else -> return fscpFailed("backup", null)
        }
        val activeBundle = try {
            when (val outcome = commands.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
                is FscpOutcome.Completed -> outcome.value.activeBundle
                else -> return fscpFailed("activate", null)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return fscpFailed("activate", null)
        }
        return when (val uploaded = api.putBundle(epoch, device, activeBundle)) {
            FscpV2PutResult.Ok -> {
                // Only this restore+activation proves the sheet password for the single tail sync.
                if (restorePassword != null) onRestorePasswordProven()
                fscpProvisioningStateFor("active")
            }
            is FscpV2PutResult.Failed ->
                fscpFailed("activate", uploaded.code ?: "status_${uploaded.status}")
        }
    }

    private suspend fun recoverThenActivate(
        owner: String,
        device: String,
        epoch: String,
    ): FscpProvisioningState {
        val envelope = when (val read = api.recoveryEnvelope(epoch, device)) {
            is FscpV2RecoveryEnvelopeRead.Failed ->
                return fscpFailed("recovery", read.code ?: "envelope")
            FscpV2RecoveryEnvelopeRead.NotFound -> return fscpProvisioningStateFor("pending")
            is FscpV2RecoveryEnvelopeRead.Found -> read
        }
        val source = when (val read = api.deviceBundle(epoch, envelope.sourceDeviceUuid)) {
            is FscpV2DeviceBundleRead.Failed ->
                return fscpFailed("recovery", read.code ?: "source")
            FscpV2DeviceBundleRead.NotFound -> return fscpFailed("recovery", "source_not_found")
            is FscpV2DeviceBundleRead.Found -> read
        }
        if (source.status != "active") return fscpFailed("recovery", "source_not_active")
        val applied = commands.applyD2dEnvelope(
            FscpV2ApplyD2dEnvelopeRequest(
                envelope = envelope.envelope,
                expiresAtUnixSeconds = envelope.expiresAtUnixSeconds,
                ownerUserUuid = owner,
                recoveryRequestId = envelope.recoveryRequestId,
                sourceBundle = source.bundle,
                sourceDeviceUuid = envelope.sourceDeviceUuid,
            ),
        )
        if (applied !is FscpOutcome.Completed) return fscpFailed("recovery", "apply")

        val approval = api.approvalRecord(device)
        if (approval is FscpV2ApprovalRead.Failed) {
            if (approval.status == 404 && approval.code == FSCP_V2_CODE_APPROVAL_NOT_FOUND) {
                return fscpFailed("activate", "not-approved")
            }
            return fscpFailed("activate", approval.code ?: "approval")
        }
        val activeBundle = try {
            when (val outcome = commands.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
                is FscpOutcome.Completed -> outcome.value.activeBundle
                else -> return fscpFailed("activate", FSCP_V2_PARSE_MALFORMED)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return fscpFailed("activate", FSCP_V2_PARSE_MALFORMED)
        }
        if (!validActiveBundle(activeBundle, owner, device, epoch)) {
            return fscpFailed("activate", "invalid-bundle")
        }
        return when (val uploaded = api.putBundle(epoch, device, activeBundle)) {
            FscpV2PutResult.Ok -> fscpProvisioningStateFor("active")
            is FscpV2PutResult.Failed -> when {
                uploaded.code == FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT -> {
                    when (val active = api.deviceList(owner)) {
                        is FscpV2DeviceListRead.Ok -> {
                            if (active.devices.any {
                                    normalizeFscpV2Id(it.deviceUuid) == normalizeFscpV2Id(device)
                                }
                            ) {
                                fscpProvisioningStateFor("active")
                            } else {
                                fscpFailed("activate", FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT)
                            }
                        }
                        is FscpV2DeviceListRead.Failed ->
                            fscpFailed("activate", active.code ?: "devices")
                    }
                }
                uploaded.code == FSCP_V2_CODE_NOT_ALLOWED_IN_ACCOUNT_STATE ->
                    fscpFailed("activate", uploaded.code)
                else -> fscpFailed("activate", uploaded.code ?: "rejected")
            }
        }
    }

    private sealed interface FscpV2EnrollOutcome {
        data object Pending : FscpV2EnrollOutcome

        data object NeedsBootstrap : FscpV2EnrollOutcome

        data class Failed(val code: String) : FscpV2EnrollOutcome
    }

    /**
     * Pending enrollment (RN `createFscpV2Enrollment.enroll` + `createV2DeviceLinking`):
     * generate the 17 pre-key ids, ensure native material for the server epoch, validate the
     * public pending bundle (including the `accountIdentity` absence rule) and PUT exactly it.
     */
    private suspend fun enrollThisDevice(owner: String, device: String): FscpV2EnrollOutcome {
        val preKeys = generatePreKeyIds(newUuid) ?: return FscpV2EnrollOutcome.Failed("params")
        val primary = api.deviceList(owner)
        if (primary !is FscpV2DeviceListRead.Ok) {
            return FscpV2EnrollOutcome.Failed(
                (primary as FscpV2DeviceListRead.Failed).code ?: "rejected",
            )
        }
        val serverEpoch = primary.primaryKeyEpochId ?: return FscpV2EnrollOutcome.NeedsBootstrap
        val material = commands.materialEnsure(
            FscpV2MaterialEnsureRequest(
                ownerUserUuid = owner,
                deviceUuid = device,
                keyEpochId = serverEpoch,
                signedPreKeyId = preKeys.signedPreKeyId,
                oneTimePreKeyIds = preKeys.oneTimePreKeyIds,
            ),
        )
        val state = (material as? FscpOutcome.Completed)?.value
            ?: return FscpV2EnrollOutcome.Failed("material")
        if (!state.hasMaterial ||
            normalizeFscpV2Id(state.deviceUuid) != normalizeFscpV2Id(device) ||
            normalizeFscpV2Id(state.keyEpochId) != normalizeFscpV2Id(serverEpoch)
        ) {
            return FscpV2EnrollOutcome.Failed("rekey-required")
        }
        val bundles = when (val outcome = commands.deviceBundles(FscpV2DeviceBundlesRequest(owner))) {
            is FscpOutcome.Completed -> outcome.value
            else -> return FscpV2EnrollOutcome.Failed("bundles")
        }
        if (!validPendingBundle(bundles.pendingBundle, owner, device, serverEpoch)) {
            return FscpV2EnrollOutcome.Failed("invalid-bundle")
        }
        return when (val uploaded = api.putBundle(serverEpoch, device, bundles.pendingBundle)) {
            FscpV2PutResult.Ok -> FscpV2EnrollOutcome.Pending
            is FscpV2PutResult.Failed -> FscpV2EnrollOutcome.Failed(uploaded.code ?: "rejected")
        }
    }

    /** First v2 primary epoch of an account that has none (RN `bootstrapV2DeviceForOwner`). */
    private suspend fun bootstrap(owner: String, device: String): FscpProvisioningState {
        // D72 password-backed backup: the first v2 epoch is sealed with the account password as
        // the backup passphrase. A passwordless genesis would mint a random client-only passphrase
        // and discard it, so the next password login opens the backup as unreadable. The ordinary
        // first bootstrap therefore stops at password-required before any preparation, instead of
        // bootstrapping without one; the caller retries once the password is in memory.
        val password = passwordProvider(owner)
        if (password.isNullOrBlank()) return fscpProvisioningStateFor("password-required")

        val preKeys = generatePreKeyIds(newUuid) ?: return fscpFailed("bootstrap", "params")
        val newKeyEpochId = newUuid()
        val idempotencyKey = newUuid()
        val uxConfirmationId = newUuid()
        val backupKeyId = newUuid()
        val createdAt = nowIso()
        if (listOf(newKeyEpochId, idempotencyKey, uxConfirmationId, backupKeyId, createdAt)
                .any { it.trim().isEmpty() }
        ) {
            return fscpFailed("bootstrap", "params")
        }
        val outcome: FscpOutcome<FscpV2BootstrapOutcomeDto> = commands.bootstrapEpochWithPassword(
            FscpV2BootstrapEpochWithPasswordRequest(
                // Exact, untrimmed password bytes: the throwaway backup passphrase is derived from
                // these bytes, so trimming would change the key.
                accountPassword = password,
                accountRecoverySessionId = null,
                accountState = FscpV2BootstrapFlowState.NotInitialized,
                backupKeyId = backupKeyId,
                createdAt = createdAt,
                deviceUuid = device,
                idempotencyKey = idempotencyKey,
                newKeyEpochId = newKeyEpochId,
                oneTimePreKeyIds = preKeys.oneTimePreKeyIds,
                ownerUserUuid = owner,
                signedPreKeyId = preKeys.signedPreKeyId,
                updatedAt = createdAt,
                uxConfirmationId = uxConfirmationId,
            ),
        )
        return when (outcome) {
            is FscpOutcome.Completed -> {
                val dto = outcome.value
                when {
                    dto.status == FscpV2BootstrapStatus.Bootstrapped &&
                        !dto.newKeyEpochId.isNullOrBlank() ->
                        fscpProvisioningStateFor("active")
                    dto.status == FscpV2BootstrapStatus.Rejected ->
                        fscpFailed("bootstrap", fscpBootstrapCodeName(dto.code) ?: "unknown")
                    else -> fscpFailed("bootstrap", null)
                }
            }
            else -> fscpFailed("bootstrap", null)
        }
    }

    private data class FscpV2PreKeyIds(
        val signedPreKeyId: String,
        val oneTimePreKeyIds: List<String>,
    )

    private fun generatePreKeyIds(newUuid: () -> String): FscpV2PreKeyIds? {
        val signedPreKeyId = newUuid()
        val oneTimePreKeyIds = List(FSCP_V2_ENROLLMENT_OPK_COUNT) { newUuid() }
        val seen = mutableSetOf<String>()
        for (id in listOf(signedPreKeyId) + oneTimePreKeyIds) {
            if (id.trim().isEmpty()) return null
            if (!seen.add(normalizeFscpV2Id(id))) return null
        }
        return FscpV2PreKeyIds(signedPreKeyId, oneTimePreKeyIds)
    }

    private companion object {
        private val ownerMutexes = mutableMapOf<String, Mutex>()

        private fun ownerMutex(owner: String): Mutex = synchronized(ownerMutexes) {
            ownerMutexes.getOrPut(owner) { Mutex() }
        }
    }
}

/** Server statuses a restored installation may resume from under its own device id. */
private val FSCP_V2_RECONCILABLE_STATUSES = setOf("active", "pending")

/** §3.2 public halves compared verbatim between the local material and the server copy. */
private val FSCP_V2_BUNDLE_PUBLIC_KEY_FIELDS = listOf(
    "identityDhPublicKeyBase64Url",
    "signingEd25519PublicKeyBase64Url",
    "signingMlDsa65PublicKeyBase64Url",
)

private val FSCP_V2_ACCOUNT_IDENTITY_FIELDS = listOf(
    "ed25519PublicKeyBase64Url",
    "mlDsa65PublicKeyBase64Url",
)

private fun fscpFailed(stage: String, code: String?): FscpProvisioningState =
    fscpProvisioningStateFor("failed", stage, code)

internal fun normalizeFscpV2Id(value: String): String = value.trim().lowercase()

/** RN `validatePendingBundle`: identity, revision 1 and the `accountIdentity` absence rule. */
private fun validPendingBundle(
    pending: JsonObject,
    owner: String,
    device: String,
    epoch: String,
): Boolean {
    val user = pending.nonBlankString("userUuid") ?: return false
    val deviceUuid = pending.nonBlankString("deviceUuid") ?: return false
    val keyEpochId = pending.nonBlankString("keyEpochId") ?: return false
    pending.nonBlankString("deviceKeyId") ?: return false
    if (normalizeFscpV2Id(user) != normalizeFscpV2Id(owner)) return false
    if (normalizeFscpV2Id(deviceUuid) != normalizeFscpV2Id(device)) return false
    if (normalizeFscpV2Id(keyEpochId) != normalizeFscpV2Id(epoch)) return false
    if (pending.intField("bundleRevision") != FSCP_V2_BUNDLE_REVISION) return false
    if (pending.containsKey("accountIdentity")) return false
    return true
}

/** RN `validateActiveBundle`: revision 1, identity/device/epoch match and a signed account identity. */
private fun validActiveBundle(
    active: JsonObject,
    owner: String,
    device: String,
    epoch: String,
): Boolean {
    if (active.intField("bundleRevision") != FSCP_V2_BUNDLE_REVISION) return false
    val user = active.nonBlankString("userUuid") ?: return false
    val deviceUuid = active.nonBlankString("deviceUuid") ?: return false
    val keyEpochId = active.nonBlankString("keyEpochId") ?: return false
    active.nonBlankString("deviceKeyId") ?: return false
    if (normalizeFscpV2Id(user) != normalizeFscpV2Id(owner)) return false
    if (normalizeFscpV2Id(deviceUuid) != normalizeFscpV2Id(device)) return false
    if (normalizeFscpV2Id(keyEpochId) != normalizeFscpV2Id(epoch)) return false
    val identity = active["accountIdentity"] as? JsonObject ?: return false
    if (identity.nonBlankString("ed25519PublicKeyBase64Url") == null) return false
    if (identity.nonBlankString("mlDsa65PublicKeyBase64Url") == null) return false
    val signature = identity["signature"] as? JsonObject ?: return false
    if (signature.nonBlankString("ed25519Base64Url") == null) return false
    if (signature.nonBlankString("mlDsa65Base64Url") == null) return false
    return true
}

/**
 * §3.2 agreement between the server record of a restored installation's own device and the
 * trusted local material of that device.
 *
 * Ids are never the trust anchor on their own: `userUuid`/`deviceUuid`/`keyEpochId`/`deviceKeyId`
 * must match normalized, the DH and signing public halves must be non-blank and exactly equal to
 * the local pending bundle, and an `active` server record must also agree with the local active
 * bundle on both account identity public halves. Signatures are left to the native material; this
 * only decides whether the local device id may replace the installation fallback.
 */
private fun localDeviceMatchesServer(
    server: JsonObject,
    pending: JsonObject,
    active: JsonObject,
    owner: String,
    device: String,
    epoch: String,
    serverStatus: String,
): Boolean {
    val serverUser = server.nonBlankString("userUuid") ?: return false
    val serverDevice = server.nonBlankString("deviceUuid") ?: return false
    val serverEpoch = server.nonBlankString("keyEpochId") ?: return false
    val serverDeviceKeyId = server.nonBlankString("deviceKeyId") ?: return false
    val localDeviceKeyId = pending.nonBlankString("deviceKeyId") ?: return false
    if (normalizeFscpV2Id(serverUser) != normalizeFscpV2Id(owner)) return false
    if (normalizeFscpV2Id(serverDevice) != normalizeFscpV2Id(device)) return false
    if (normalizeFscpV2Id(serverEpoch) != normalizeFscpV2Id(epoch)) return false
    if (normalizeFscpV2Id(serverDeviceKeyId) != normalizeFscpV2Id(localDeviceKeyId)) return false
    for (field in FSCP_V2_BUNDLE_PUBLIC_KEY_FIELDS) {
        val serverValue = server.nonBlankString(field) ?: return false
        val localValue = pending.nonBlankString(field) ?: return false
        if (serverValue != localValue) return false
    }
    if (serverStatus != "active") return true
    if (!validActiveBundle(active, owner, device, epoch)) return false
    val serverIdentity = server["accountIdentity"] as? JsonObject ?: return false
    val localIdentity = active["accountIdentity"] as? JsonObject ?: return false
    for (field in FSCP_V2_ACCOUNT_IDENTITY_FIELDS) {
        val serverValue = serverIdentity.nonBlankString(field) ?: return false
        val localValue = localIdentity.nonBlankString(field) ?: return false
        if (serverValue != localValue) return false
    }
    return true
}
