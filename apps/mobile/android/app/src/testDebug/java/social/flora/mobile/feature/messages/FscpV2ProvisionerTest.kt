package social.flora.mobile.feature.messages

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpV2BackupOutcomeCode
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapFlowState
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeCode
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2D2dAppliedDto

class FscpV2ProvisionerTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val device = "33333333-3333-4333-8333-333333333333"
    private val epoch = "22222222-2222-4222-8222-222222222222"
    private val sourceDevice = "44444444-4444-4444-8444-444444444444"

    private val pendingBundle by lazy { fscpV2PendingBundleJson(owner, device, epoch) }
    private val activeBundle by lazy { fscpV2ActiveBundleJson(owner, device, epoch) }
    private val sourceBundle by lazy { fscpV2ActiveBundleJson(owner, sourceDevice, epoch) }

    private fun restoredDto(epochsApplied: Long = 2L) = FscpV2BackupOutcomeDto(
        backupRevision = null,
        code = null,
        epochsApplied = epochsApplied,
        ownerUserUuid = owner,
        requestId = 7L,
        status = FscpV2BackupOutcomeStatus.Restored,
    )

    private fun provisioner(
        commands: FakeFscpV2Commands,
        api: FakeFscpV2Api,
        password: String? = null,
        deviceProvider: () -> String = { device },
        onVerifiedDevice: ((String, String) -> Unit)? = null,
        historyBackup: FscpV2HistoryBackupSession? = null,
    ): FscpV2Provisioner = FscpV2Provisioner(
        commands = commands,
        api = api,
        deviceUuidProvider = deviceProvider,
        passwordProvider = { password },
        newUuid = fscpV2TestUuidSequence(),
        nowIso = { "2026-12-26T12:00:00.000Z" },
        historyBackup = historyBackup,
        onVerifiedDevice = onVerifiedDevice,
    )

    private val historyKdf = FscpHistoryBackupKdf(
        name = "argon2id",
        memoryKiB = 65_536,
        iterations = 3,
        parallelism = 1,
        saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 7 }),
    )
    private val historyMaterial = FscpHistoryBackupKeyMaterial(
        keyBase64Url = fscpHistoryBase64Url(ByteArray(32) { 9 }),
        kdf = historyKdf,
    )

    private class BlockingHistoryTransport : FscpV2Transport {
        val started = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        @Volatile var requests = 0

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            requests += 1
            started.complete(Unit)
            release.await()
            return FscpV2HttpResponse(404, null)
        }
    }

    private fun historySession(transport: FscpV2Transport): FscpV2HistoryBackupSession =
        FscpV2HistoryBackupSession(
            transport = transport,
            getPassword = { null },
            getDeviceUuid = { device },
            keyStore = object : FscpV2HistoryBackupKeyStore {
                override fun load(ownerUserUuid: String): FscpHistoryBackupKeyMaterial = historyMaterial
                override fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial) {}
                override fun clear(ownerUserUuid: String) {}
                override fun clearAll() {}
            },
            getPrimaryKeyEpochId = { epoch },
            scope = CoroutineScope(Dispatchers.Unconfined),
            now = { "2026-12-26T12:00:00.000Z" },
            nowMs = { 1L },
            flushDelayMs = 0L,
        )

    private fun activeDeviceApi(): FakeFscpV2Api = FakeFscpV2Api().apply {
        deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
        deviceBundleResult = FscpV2DeviceBundleRead.Found("active", activeBundle)
    }

    @Test
    fun `enrolls pending bundle restores backup and activates when approval is off`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "no material")
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesQueue += FscpOutcome.Completed(
            fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
        )
        commands.materialEnsureResult = FscpOutcome.Completed(
            fscpV2MaterialState(owner, device, epoch),
        )
        commands.restoreResult = FscpOutcome.Completed(restoredDto())
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = false
        }

        val result = provisioner(commands, api, password = "account-pass").provision(owner)

        assertEquals(FscpProvisioningState.Active, result)
        assertEquals(listOf("deviceList", "putBundle", "requireApproval", "putBundle"), api.calls)
        assertEquals(pendingBundle, api.putBundles[0].bundle)
        assertEquals(epoch, api.putBundles[0].keyEpochId)
        assertEquals(device, api.putBundles[0].deviceUuid)
        assertEquals(activeBundle, api.putBundles[1].bundle)

        val material = commands.materialEnsureRequests.single()
        assertEquals(owner, material.ownerUserUuid)
        assertEquals(device, material.deviceUuid)
        assertEquals(epoch, material.keyEpochId)
        assertTrue(material.signedPreKeyId.isNotBlank())
        assertEquals(FSCP_V2_ENROLLMENT_OPK_COUNT, material.oneTimePreKeyIds.size)
        val allIds = listOf(material.signedPreKeyId) + material.oneTimePreKeyIds
        assertEquals(allIds.size, allIds.map { it.lowercase() }.toSet().size)
        assertTrue(allIds.all { UUID_V4.matches(it) })

        val restore = commands.restoreRequests.single()
        assertEquals("account-pass", restore.password)
        assertEquals(epoch, restore.primaryKeyEpochId)
        assertEquals(owner, restore.ownerUserUuid)
    }

    @Test
    fun `approval off without password stops at password-required after enrollment`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "no material")
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.materialEnsureResult = FscpOutcome.Completed(fscpV2MaterialState(owner, device, epoch))
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = false
        }

        val result = provisioner(commands, api, password = null).provision(owner)

        assertEquals(FscpProvisioningState.PasswordRequired, result)
        assertEquals(listOf(pendingBundle), api.putBundles.map { it.bundle })
        assertTrue(commands.restoreRequests.isEmpty())
    }

    @Test
    fun `already-active device restores backup best-effort and returns already-active`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
            )
            restoreResult = FscpOutcome.Completed(restoredDto())
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            deviceBundleResult = FscpV2DeviceBundleRead.Found("active", activeBundle)
        }

        val result = provisioner(commands, api, password = "pw").provision(owner)

        assertEquals(FscpProvisioningState.AlreadyActive, result)
        assertEquals(epoch, commands.restoreRequests.single().primaryKeyEpochId)
        assertTrue(api.putBundles.isEmpty())

        commands.restoreResult = FscpOutcome.Unavailable
        assertEquals(
            FscpProvisioningState.AlreadyActive,
            provisioner(commands, api, password = "pw").provision(owner),
        )
    }

    @Test
    fun `approval required returns pending while the recovery envelope is absent`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pendingBundle)
            requireApproval = true
            recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.NotFound
        }

        val result = provisioner(commands, api).provision(owner)

        assertEquals(FscpProvisioningState.Pending, result)
        assertTrue(commands.applyD2dRequests.isEmpty())
        assertTrue(api.putBundles.isEmpty())
    }

    @Test
    fun `approval required applies recovery envelope and activates after approval`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesResult = FscpOutcome.Completed(
            fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
        )
        commands.applyD2dResult = FscpOutcome.Completed(
            FscpV2D2dAppliedDto(epochsApplied = 3L, recoveryRequestId = "recovery-1", requestId = 9L),
        )
        val envelope = buildJsonObject { put("ciphertext", "sealed") }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = true
            recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.Found(
                envelope = envelope,
                sourceDeviceUuid = sourceDevice,
                recoveryRequestId = "recovery-1",
                createdAt = "2026-12-26T11:55:00.000Z",
                expiresAt = "2026-12-26T12:05:00.000Z",
                expiresAtUnixSeconds = 1_800_000_000L,
            )
            approvalResult = FscpV2ApprovalRead.Ok
            deviceBundleHandler = { _, deviceUuid ->
                if (deviceUuid == sourceDevice) {
                    FscpV2DeviceBundleRead.Found("active", sourceBundle)
                } else {
                    FscpV2DeviceBundleRead.Found("pending", pendingBundle)
                }
            }
        }

        val result = provisioner(commands, api).provision(owner)

        assertEquals(FscpProvisioningState.Active, result)
        val applied = commands.applyD2dRequests.single()
        assertEquals(envelope, applied.envelope)
        assertEquals(sourceDevice, applied.sourceDeviceUuid)
        assertEquals("recovery-1", applied.recoveryRequestId)
        assertEquals(1_800_000_000L, applied.expiresAtUnixSeconds)
        assertEquals(sourceBundle, applied.sourceBundle)
        assertEquals(owner, applied.ownerUserUuid)
        assertEquals(listOf(activeBundle), api.putBundles.map { it.bundle })
    }

    @Test
    fun `missing approval record fails activation cleanly`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle, active = activeBundle))
            applyD2dResult = FscpOutcome.Completed(
                FscpV2D2dAppliedDto(epochsApplied = 1L, recoveryRequestId = "recovery-1", requestId = 9L),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = true
            recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.Found(
                envelope = buildJsonObject { put("ciphertext", "sealed") },
                sourceDeviceUuid = sourceDevice,
                recoveryRequestId = "recovery-1",
                createdAt = "2026-12-26T11:55:00.000Z",
                expiresAt = "2026-12-26T12:05:00.000Z",
                expiresAtUnixSeconds = 1_800_000_000L,
            )
            approvalResult = FscpV2ApprovalRead.Failed(404, FSCP_V2_CODE_APPROVAL_NOT_FOUND)
            deviceBundleHandler = { _, deviceUuid ->
                if (deviceUuid == sourceDevice) {
                    FscpV2DeviceBundleRead.Found("active", sourceBundle)
                } else {
                    FscpV2DeviceBundleRead.Found("pending", pendingBundle)
                }
            }
        }

        val result = provisioner(commands, api).provision(owner)

        assertEquals(FscpProvisioningState.Failed("activate", "not-approved"), result)
        assertTrue(api.putBundles.isEmpty())
    }

    @Test
    fun `invalid active bundle is never uploaded on the approval path`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(
                    pending = pendingBundle,
                    active = fscpV2ActiveBundleJson(owner, device, epoch, withIdentitySignature = false),
                ),
            )
            applyD2dResult = FscpOutcome.Completed(
                FscpV2D2dAppliedDto(epochsApplied = 1L, recoveryRequestId = "recovery-1", requestId = 9L),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = true
            recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.Found(
                envelope = buildJsonObject { put("ciphertext", "sealed") },
                sourceDeviceUuid = sourceDevice,
                recoveryRequestId = "recovery-1",
                createdAt = "2026-12-26T11:55:00.000Z",
                expiresAt = "2026-12-26T12:05:00.000Z",
                expiresAtUnixSeconds = 1_800_000_000L,
            )
            approvalResult = FscpV2ApprovalRead.Ok
            deviceBundleHandler = { _, deviceUuid ->
                if (deviceUuid == sourceDevice) {
                    FscpV2DeviceBundleRead.Found("active", sourceBundle)
                } else {
                    FscpV2DeviceBundleRead.Found("pending", pendingBundle)
                }
            }
        }

        val result = provisioner(commands, api).provision(owner)

        assertEquals(FscpProvisioningState.Failed("activate", "invalid-bundle"), result)
        assertTrue(api.putBundles.isEmpty())
    }

    @Test
    fun `unbootstrapped account bootstraps first epoch with password and reports active`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bootstrapResult = FscpOutcome.Completed(
                FscpV2BootstrapOutcomeDto(
                    code = null,
                    newKeyEpochId = "55555555-5555-4555-8555-555555555555",
                    ownerUserUuid = owner,
                    requestId = 4L,
                    status = FscpV2BootstrapStatus.Bootstrapped,
                ),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(null, emptyList())
        }

        val result = provisioner(commands, api, password = "account-pass").provision(owner)

        assertEquals(FscpProvisioningState.Active, result)
        assertTrue(commands.bootstrapRequests.isEmpty())
        val request = commands.bootstrapPasswordRequests.single()
        assertEquals("account-pass", request.accountPassword)
        assertEquals(FscpV2BootstrapFlowState.NotInitialized, request.accountState)
        assertEquals(null, request.accountRecoverySessionId)
        assertEquals(owner, request.ownerUserUuid)
        assertEquals(device, request.deviceUuid)
        assertEquals(FSCP_V2_ENROLLMENT_OPK_COUNT, request.oneTimePreKeyIds.size)
        assertEquals(request.oneTimePreKeyIds.size, request.oneTimePreKeyIds.toSet().size)
        assertTrue(request.newKeyEpochId.isNotBlank())
        assertTrue(request.idempotencyKey.isNotBlank())
        assertTrue(request.uxConfirmationId.isNotBlank())
        assertTrue(request.backupKeyId.isNotBlank())
        assertEquals("2026-12-26T12:00:00.000Z", request.createdAt)
    }

    @Test
    fun `bootstrap with password maps rejections and never calls a passwordless genesis`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bootstrapResult = FscpOutcome.Completed(
                FscpV2BootstrapOutcomeDto(
                    code = FscpV2BootstrapOutcomeCode.NotAllowed,
                    newKeyEpochId = null,
                    ownerUserUuid = owner,
                    requestId = 4L,
                    status = FscpV2BootstrapStatus.Rejected,
                ),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(null, emptyList())
        }

        val result = provisioner(commands, api, password = "account-pass").provision(owner)

        assertEquals(FscpProvisioningState.Failed("bootstrap", "notAllowed"), result)
        assertTrue(commands.bootstrapRequests.isEmpty())
        assertEquals(
            FSCP_V2_ENROLLMENT_OPK_COUNT,
            commands.bootstrapPasswordRequests.single().oneTimePreKeyIds.size,
        )
    }

    @Test
    fun `bootstrap without password requires it before any bootstrap command`() = runBlocking {
        fun unbootstrappedApi() = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(null, emptyList())
        }

        // Absent and whitespace-only passwords are both "no password": the ordinary first
        // bootstrap must stop at password-required and never run a passwordless genesis, which
        // would mint a random D40 passphrase and discard it (making the next login unreadable).
        for (missing in listOf(null, "   ")) {
            val commands = FakeFscpV2Commands()

            val result = provisioner(commands, unbootstrappedApi(), password = missing).provision(owner)

            assertEquals(FscpProvisioningState.PasswordRequired, result)
            assertTrue(commands.bootstrapRequests.isEmpty())
            assertTrue(commands.bootstrapPasswordRequests.isEmpty())
            assertTrue(commands.materialEnsureRequests.isEmpty())
        }

        // Once the password is available the real bootstrap resumes and seals the first backup
        // with the exact, untrimmed account password bytes (surrounding spaces and Unicode).
        val exactPassword = "  s3cret Пароль  "
        val commands = FakeFscpV2Commands().apply {
            bootstrapResult = FscpOutcome.Completed(
                FscpV2BootstrapOutcomeDto(
                    code = null,
                    newKeyEpochId = "55555555-5555-4555-8555-555555555555",
                    ownerUserUuid = owner,
                    requestId = 4L,
                    status = FscpV2BootstrapStatus.Bootstrapped,
                ),
            )
        }

        val result = provisioner(commands, unbootstrappedApi(), password = exactPassword).provision(owner)

        assertEquals(FscpProvisioningState.Active, result)
        assertTrue(commands.bootstrapRequests.isEmpty())
        assertEquals(exactPassword, commands.bootstrapPasswordRequests.single().accountPassword)
    }

    @Test
    fun `pending bundle from a foreign epoch requires rekey instead of overwriting`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = fscpV2PendingBundleJson(owner, device, "foreign-epoch")),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
        }

        val result = provisioner(commands, api, password = "pw").provision(owner)

        assertEquals(FscpProvisioningState.Failed("material", "rekey-required"), result)
        assertTrue(api.putBundles.isEmpty())
        assertTrue(commands.materialEnsureRequests.isEmpty())
    }

    @Test
    fun `pending bundle with accountIdentity on enrollment is refused`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "no material")
        commands.bundlesQueue += FscpOutcome.Completed(
            fscpV2BundlesDto(
                pending = fscpV2PendingBundleJson(
                    owner,
                    device,
                    epoch,
                    withAccountIdentity = true,
                ),
            ),
        )
        commands.materialEnsureResult = FscpOutcome.Completed(fscpV2MaterialState(owner, device, epoch))
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            requireApproval = false
        }

        val result = provisioner(commands, api, password = "pw").provision(owner)

        assertEquals(FscpProvisioningState.Failed("enroll", "invalid-bundle"), result)
        assertTrue(api.putBundles.isEmpty())
    }

    @Test
    fun `restore rejection maps closed backup codes`() = runBlocking {
        fun baseCommands() = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pendingBundle)
            requireApproval = false
        }

        val unreadable = baseCommands().apply {
            restoreResult = FscpOutcome.Completed(
                FscpV2BackupOutcomeDto(
                    backupRevision = null,
                    code = FscpV2BackupOutcomeCode.Unreadable,
                    epochsApplied = null,
                    ownerUserUuid = owner,
                    requestId = 5L,
                    status = FscpV2BackupOutcomeStatus.Rejected,
                ),
            )
        }
        assertEquals(
            FscpProvisioningState.Failed("backup", "unreadable"),
            provisioner(unreadable, api, password = "wrong").provision(owner),
        )

        val missing = baseCommands().apply {
            restoreResult = FscpOutcome.Completed(
                FscpV2BackupOutcomeDto(
                    backupRevision = null,
                    code = null,
                    epochsApplied = null,
                    ownerUserUuid = owner,
                    requestId = 5L,
                    status = FscpV2BackupOutcomeStatus.Missing,
                ),
            )
        }
        assertEquals(
            FscpProvisioningState.Failed("backup", "missing"),
            provisioner(missing, api, password = "pw").provision(owner),
        )
        assertTrue(api.putBundles.isEmpty())
    }

    @Test
    fun `blank owner or device fails before any command`() = runBlocking {
        val commands = FakeFscpV2Commands()
        val api = FakeFscpV2Api()
        assertEquals(
            FscpProvisioningState.Failed("params", null),
            provisioner(commands, api).provision("   "),
        )
        assertEquals(
            FscpProvisioningState.Failed("params", null),
            provisioner(commands, api, deviceProvider = { "  " }).provision(owner),
        )
        assertTrue(commands.order.isEmpty())
        assertTrue(api.calls.isEmpty())
    }

    @Test
    fun `enrollment revision conflict returns failed enroll with server code`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "no material")
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.materialEnsureResult = FscpOutcome.Completed(fscpV2MaterialState(owner, device, epoch))
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "device-key-id")))
            putBundleResult = FscpV2PutResult.Failed(409, FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT)
        }

        val result = provisioner(commands, api, password = "pw").provision(owner)

        assertEquals(
            FscpProvisioningState.Failed("enroll", FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT),
            result,
        )
        assertFalse(api.putBundles.isEmpty())
        assertEquals(1, api.putBundles.size)
    }

    // --- Restored install: the local material keeps its own device id, the Kotlin store is fresh ----

    private val installDevice = "55555555-5555-4555-8555-555555555555"
    private val foreignOwner = "99999999-9999-4999-8999-999999999999"

    /**
     * §3.2 public halves the reconciliation compares; the shared fixtures carry only the ids.
     * Defaults stand for the trusted local material of [device].
     */
    private fun JsonObject.withSecurityFields(
        identityDh: String = LOCAL_IDENTITY_DH,
        signingEd25519: String = LOCAL_SIGNING_ED25519,
        signingMlDsa65: String = LOCAL_SIGNING_ML_DSA65,
    ): JsonObject = JsonObject(
        this + mapOf(
            "identityDhPublicKeyBase64Url" to JsonPrimitive(identityDh),
            "signingEd25519PublicKeyBase64Url" to JsonPrimitive(signingEd25519),
            "signingMlDsa65PublicKeyBase64Url" to JsonPrimitive(signingMlDsa65),
        ),
    )

    private fun JsonObject.withAccountIdentityKeys(ed25519: String, mlDsa65: String): JsonObject {
        val identity = this["accountIdentity"] as? JsonObject ?: return this
        return JsonObject(
            this + (
                "accountIdentity" to JsonObject(
                    identity + mapOf(
                        "ed25519PublicKeyBase64Url" to JsonPrimitive(ed25519),
                        "mlDsa65PublicKeyBase64Url" to JsonPrimitive(mlDsa65),
                    ),
                )
                ),
        )
    }

    private val localPending by lazy { pendingBundle.withSecurityFields() }
    private val localActive by lazy { activeBundle.withSecurityFields() }

    private fun reconciledCommands(
        pending: JsonObject = localPending,
        active: JsonObject = localActive,
    ): FakeFscpV2Commands = FakeFscpV2Commands().apply {
        bundlesResult = FscpOutcome.Completed(fscpV2BundlesDto(pending = pending, active = active))
    }

    private fun reconciledApi(serverRecord: FscpV2DeviceBundleRead): FakeFscpV2Api =
        FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(
                epoch,
                listOf(FscpV2DeviceRef(device, "device-key-id")),
            )
            deviceBundleResult = serverRecord
            requireApproval = false
        }

    @Test
    fun `restored install keeps an active local device and binds the verified id per owner`() = runBlocking {
        val commands = reconciledCommands().apply { restoreResult = FscpOutcome.Unavailable }
        val api = reconciledApi(FscpV2DeviceBundleRead.Found("active", localActive))
        val resolver = FscpV2OwnerDeviceIds { installDevice }
        val verified = mutableListOf<Pair<String, String>>()

        val result = provisioner(
            commands,
            api,
            password = "pw",
            deviceProvider = { installDevice },
            onVerifiedDevice = { ownerUuid, deviceUuid ->
                verified += ownerUuid to deviceUuid
                resolver.remember(ownerUuid, deviceUuid)
            },
        ).provision(owner)

        assertEquals(FscpProvisioningState.AlreadyActive, result)
        assertEquals(listOf(owner to device), verified)
        // Unreadable backup keeps the healthy device: no activation PUT, no enrollment, no clear.
        assertTrue(api.putBundles.isEmpty())
        assertTrue(commands.materialEnsureRequests.isEmpty())
        assertEquals(epoch, commands.restoreRequests.single().primaryKeyEpochId)
        assertEquals(device, resolver.get(owner))
        assertEquals(device, resolver.get("  " + owner.uppercase() + "  "))
        assertEquals(installDevice, resolver.get(foreignOwner))
        resolver.clear()
        assertEquals(installDevice, resolver.get(owner))
    }

    @Test
    fun `restored install keeps a pending local device on the approval path`() = runBlocking {
        val commands = reconciledCommands().apply { restoreResult = FscpOutcome.Completed(restoredDto()) }
        val api = reconciledApi(FscpV2DeviceBundleRead.Found("pending", localPending))
        val verified = mutableListOf<Pair<String, String>>()
        val callback = { ownerUuid: String, deviceUuid: String -> verified += ownerUuid to deviceUuid }

        val passwordless = provisioner(
            commands,
            api,
            password = null,
            deviceProvider = { installDevice },
            onVerifiedDevice = callback,
        ).provision(owner)

        assertEquals(FscpProvisioningState.PasswordRequired, passwordless)
        assertEquals(listOf(owner to device), verified)
        assertTrue(api.putBundles.isEmpty())
        assertTrue(commands.restoreRequests.isEmpty())

        val activated = provisioner(
            commands,
            api,
            password = "pw",
            deviceProvider = { installDevice },
            onVerifiedDevice = callback,
        ).provision(owner)

        assertEquals(FscpProvisioningState.Active, activated)
        assertEquals(device, api.putBundles.single().deviceUuid)
        assertEquals(epoch, api.putBundles.single().keyEpochId)
        assertEquals(localActive, api.putBundles.single().bundle)
    }

    @Test
    fun `mismatched install without a callback keeps the rekey refusal`() = runBlocking {
        val commands = reconciledCommands().apply { restoreResult = FscpOutcome.Completed(restoredDto()) }
        val api = reconciledApi(FscpV2DeviceBundleRead.Found("active", localActive))

        val result = provisioner(
            commands,
            api,
            password = "pw",
            deviceProvider = { installDevice },
        ).provision(owner)

        assertEquals(FscpProvisioningState.Failed("material", "rekey-required"), result)
        assertTrue(api.putBundles.isEmpty())
        assertTrue(commands.restoreRequests.isEmpty())
        assertTrue(commands.materialEnsureRequests.isEmpty())
    }

    @Test
    fun `reconciliation refuses unverified material without binding or writes`() = runBlocking {
        data class Case(
            val name: String,
            val pending: JsonObject,
            val active: JsonObject,
            val serverRecord: FscpV2DeviceBundleRead,
            val expected: FscpProvisioningState,
        )

        val rekey = FscpProvisioningState.Failed("material", "rekey-required")
        val cases = listOf(
            Case(
                "foreign epoch",
                fscpV2PendingBundleJson(owner, device, "foreign-epoch").withSecurityFields(),
                localActive,
                FscpV2DeviceBundleRead.Found("active", localActive),
                rekey,
            ),
            Case(
                "foreign owner",
                fscpV2PendingBundleJson(foreignOwner, device, epoch).withSecurityFields(),
                localActive,
                FscpV2DeviceBundleRead.Found("active", localActive),
                rekey,
            ),
            Case(
                "server does not know the local device",
                localPending,
                localActive,
                FscpV2DeviceBundleRead.NotFound,
                rekey,
            ),
            Case(
                "revoked local device",
                localPending,
                localActive,
                FscpV2DeviceBundleRead.Found("revoked", localActive),
                FscpProvisioningState.Failed("material", "revoked"),
            ),
            Case(
                "different signing key",
                localPending,
                localActive,
                FscpV2DeviceBundleRead.Found(
                    "active",
                    localActive.withSecurityFields(signingEd25519 = "sign-ed-foreign"),
                ),
                rekey,
            ),
            Case(
                "different identity dh key",
                localPending,
                localActive,
                FscpV2DeviceBundleRead.Found(
                    "pending",
                    localPending.withSecurityFields(identityDh = "dh-foreign"),
                ),
                rekey,
            ),
            Case(
                "foreign account identity",
                localPending,
                localActive,
                FscpV2DeviceBundleRead.Found(
                    "active",
                    localActive.withAccountIdentityKeys("ed-foreign", "ml-foreign"),
                ),
                rekey,
            ),
            Case(
                "blank local key material",
                localPending.withSecurityFields(signingMlDsa65 = "   "),
                localActive,
                FscpV2DeviceBundleRead.Found("pending", localPending),
                rekey,
            ),
            Case(
                "non-canonical local device id",
                fscpV2PendingBundleJson(owner, "not-a-uuid", epoch).withSecurityFields(),
                localActive,
                FscpV2DeviceBundleRead.Found("pending", localPending),
                rekey,
            ),
        )

        for (case in cases) {
            val commands = reconciledCommands(pending = case.pending, active = case.active)
                .apply { restoreResult = FscpOutcome.Completed(restoredDto()) }
            val api = reconciledApi(case.serverRecord)
            val verified = mutableListOf<Pair<String, String>>()

            val result = provisioner(
                commands,
                api,
                password = "pw",
                deviceProvider = { installDevice },
                onVerifiedDevice = { ownerUuid, deviceUuid -> verified += ownerUuid to deviceUuid },
            ).provision(owner)

            assertEquals(case.name, case.expected, result)
            assertTrue(case.name, verified.isEmpty())
            assertTrue(case.name, api.putBundles.isEmpty())
            assertTrue(case.name, commands.restoreRequests.isEmpty())
            assertTrue(case.name, commands.materialEnsureRequests.isEmpty())
            assertTrue(case.name, commands.applyD2dRequests.isEmpty())
        }
    }

    @Test
    fun `provision requests history sync without awaiting its completion`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
            )
            restoreResult = FscpOutcome.Completed(restoredDto())
        }
        val transport = BlockingHistoryTransport()
        val session = historySession(transport)
        val provisioner = provisioner(
            commands,
            activeDeviceApi(),
            password = "pw",
            historyBackup = session,
        )

        val result = provisioner.provision(owner)

        assertEquals(FscpProvisioningState.AlreadyActive, result)
        withTimeout(5_000L) { transport.started.await() }
        assertFalse(transport.release.isCompleted)
        assertEquals(1, transport.requests)
        transport.release.complete(Unit)
        session.flush(owner)
    }

    @Test
    fun `active device skips repeat restore while owner is marked and reset allows retry`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
            )
            restoreResult = FscpOutcome.Completed(restoredDto())
        }
        val provisioner = provisioner(commands, activeDeviceApi(), password = "pw")

        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(1, commands.restoreRequests.size)
        assertEquals("pw", commands.restoreRequests.single().password)

        // A fresh pass on the same process instance reuses the restored marker.
        commands.restoreResult = FscpOutcome.Unavailable
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(1, commands.restoreRequests.size)

        // Wipe clears the marker, so the next pass restores again.
        provisioner.resetRestoredKeyBackupOwners()
        commands.restoreResult = FscpOutcome.Completed(restoredDto())
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(2, commands.restoreRequests.size)
    }

    @Test
    fun `failed active backup restore does not mark owner and retries on next pass`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
            )
            restoreResult = FscpOutcome.Unavailable
        }
        val provisioner = provisioner(commands, activeDeviceApi(), password = "pw")

        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(1, commands.restoreRequests.size)

        commands.restoreResult = FscpOutcome.Completed(
            FscpV2BackupOutcomeDto(
                backupRevision = null,
                code = FscpV2BackupOutcomeCode.Unreadable,
                epochsApplied = null,
                ownerUserUuid = owner,
                requestId = 7L,
                status = FscpV2BackupOutcomeStatus.Rejected,
            ),
        )
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(2, commands.restoreRequests.size)
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(3, commands.restoreRequests.size)

        commands.restoreResult = FscpOutcome.Completed(restoredDto())
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(4, commands.restoreRequests.size)
        // The successful restore marked the owner: the next pass does not restore again.
        provisioner.provision(owner)
        assertEquals(4, commands.restoreRequests.size)
    }

    @Test
    fun `active device never consumes the unlock sheet restore password`() = runBlocking {
        val commands = FakeFscpV2Commands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
            )
            restoreResult = FscpOutcome.Completed(restoredDto())
        }
        val provisioner = provisioner(commands, activeDeviceApi(), password = null)

        val result = provisioner.provision(owner, restorePassword = "sheet-pass")

        assertEquals(FscpProvisioningState.AlreadyActive, result)
        assertTrue(commands.restoreRequests.isEmpty())
    }

    @Test
    fun `successful activation marks owner so the active pass skips restore`() = runBlocking {
        val commands = FakeFscpV2Commands()
        commands.bundlesQueue += FscpOutcome.Rejected(social.flora.ffi.FfiAbi.FSCP_ERROR, "no material")
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesQueue += FscpOutcome.Completed(fscpV2BundlesDto(pending = pendingBundle))
        commands.bundlesQueue += FscpOutcome.Completed(
            fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
        )
        commands.materialEnsureResult = FscpOutcome.Completed(
            fscpV2MaterialState(owner, device, epoch),
        )
        commands.restoreResult = FscpOutcome.Completed(restoredDto())
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(
                epoch,
                listOf(FscpV2DeviceRef(device, "device-key-id")),
            )
            deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pendingBundle)
            requireApproval = false
        }
        val provisioner = provisioner(commands, api, password = "pw")

        assertEquals(FscpProvisioningState.Active, provisioner.provision(owner))
        assertEquals(1, commands.restoreRequests.size)

        commands.bundlesResult = FscpOutcome.Completed(
            fscpV2BundlesDto(pending = pendingBundle, active = activeBundle),
        )
        api.deviceBundleResult = FscpV2DeviceBundleRead.Found("active", activeBundle)
        assertEquals(FscpProvisioningState.AlreadyActive, provisioner.provision(owner))
        assertEquals(1, commands.restoreRequests.size)
    }

    @Test
    fun `owner device ids isolate owners and fall back to the install id`() {
        val resolver = FscpV2OwnerDeviceIds { installDevice }

        assertEquals(installDevice, resolver.get(owner))
        resolver.remember("  " + owner.uppercase() + "  ", device.uppercase())
        assertEquals(device, resolver.get(owner))
        assertEquals(device, resolver.get(" " + owner + " "))
        assertEquals(installDevice, resolver.get(foreignOwner))

        resolver.remember(owner, "not-a-uuid")
        assertEquals(device, resolver.get(owner))
        resolver.remember("   ", device)
        assertEquals(installDevice, resolver.get(foreignOwner))

        resolver.clear()
        assertEquals(installDevice, resolver.get(owner))
    }

    private companion object {
        val UUID_V4 = Regex("^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
        const val LOCAL_IDENTITY_DH = "dh-local"
        const val LOCAL_SIGNING_ED25519 = "sign-ed-local"
        const val LOCAL_SIGNING_ML_DSA65 = "sign-ml-local"
    }
}
