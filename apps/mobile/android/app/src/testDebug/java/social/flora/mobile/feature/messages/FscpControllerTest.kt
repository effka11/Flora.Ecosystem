package social.flora.mobile.feature.messages

import java.util.Base64
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiEvent
import social.flora.ffi.FscpEvent
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.BridgeFscpBootstrapStatus
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.FscpBootstrapEventDto
import social.flora.ffi.contracts.FscpBootstrapResultDto
import social.flora.ffi.contracts.FscpMaterialRequest
import social.flora.ffi.contracts.FscpResolveRequest
import social.flora.ffi.contracts.FscpSyncOnLoginRequest
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeCode
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapFlowState
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeCode
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceApproverStatus
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2IdentityBindingVerdict
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest
import social.flora.ffi.contracts.FscpV2RotateKeyBackupPassphraseRequest
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendAttemptOutcome
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRetryAction
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SessionDto
import social.flora.ffi.contracts.FscpV2SignDeviceApprovalRequest
import social.flora.mobile.media.FscpMediaEncryption

class FscpControllerTest {
    private val owner = "00000000-0000-4000-8000-000000000599"
    private val peer = "00000000-0000-4000-8000-000000000511"
    private val device = "00000000-0000-4000-8000-000000000591"
    private val epoch = "00000000-0000-4000-8000-000000000523"
    private val hex = "0123456789abcdef".repeat(8)
    private val conversation = "00000000-0000-4000-8000-000000000501"

    private class FakeGateway : FscpCommandGateway {
        var resolveResult: FscpOutcome<FscpBootstrapEventDto> = FscpOutcome.Unavailable

        /** Holds `resolve` in flight so a test can publish events before the first verdict lands. */
        var resolveGate: CompletableDeferred<Unit>? = null

        /** Thrown from `resolve` to exercise the exception/cancellation funnel. */
        var resolveThrows: Throwable? = null
        var syncResult: FscpOutcome<FscpBootstrapEventDto> = FscpOutcome.Unavailable
        var clearResult: FscpOutcome<Unit> = FscpOutcome.Completed(Unit)
        var restoreResult: FscpOutcome<FscpV2BackupOutcomeDto> = FscpOutcome.Unavailable
        var rotateResult: FscpOutcome<FscpV2BackupOutcomeDto> = FscpOutcome.Unavailable
        var bootstrapResult: FscpOutcome<FscpV2BootstrapOutcomeDto> = FscpOutcome.Unavailable
        var bootstrapEpochResult: FscpOutcome<FscpV2BootstrapOutcomeDto> = FscpOutcome.Unavailable
        var bundlesResult: FscpOutcome<FscpV2DeviceBundlesDto> = FscpOutcome.Unavailable
        val bundlesQueue = ArrayDeque<FscpOutcome<FscpV2DeviceBundlesDto>>()
        var materialEnsureResult: FscpOutcome<FscpV2MaterialStateDto> = FscpOutcome.Unavailable
        var applyD2dResult: FscpOutcome<FscpV2D2dAppliedDto> = FscpOutcome.Unavailable
        var establishResult: FscpOutcome<FscpV2SessionDto> = FscpOutcome.Unavailable
        var safetyResult: FscpOutcome<FscpV2SafetyNumberDto> = FscpOutcome.Unavailable
        var sendResult: FscpOutcome<FscpV2SentDto> = FscpOutcome.Unavailable
        var receiveResult: FscpOutcome<FscpV2ReceivedDto> = FscpOutcome.Unavailable
        var previewResult: FscpOutcome<FscpV2ReceivedDto> = FscpOutcome.Unavailable
        val retryResults = ArrayDeque<FscpOutcome<FscpV2SendRetryDto>>()
        var approvalResult: FscpOutcome<FscpV2DeviceApprovalDto> = FscpOutcome.Unavailable

        val order = mutableListOf<String>()
        val resolveRequests = mutableListOf<FscpResolveRequest>()
        val syncRequests = mutableListOf<FscpSyncOnLoginRequest>()
        val restoreRequests = mutableListOf<FscpV2RestoreKeyBackupRequest>()
        val rotateRequests = mutableListOf<FscpV2RotateKeyBackupPassphraseRequest>()
        val bootstrapRequests = mutableListOf<FscpV2BootstrapEpochWithPasswordRequest>()
        val bootstrapEpochRequests = mutableListOf<FscpV2BootstrapEpochRequest>()
        val materialEnsureRequests = mutableListOf<FscpV2MaterialEnsureRequest>()
        val applyD2dRequests = mutableListOf<FscpV2ApplyD2dEnvelopeRequest>()
        val establishRequests = mutableListOf<FscpV2EstablishOutboundRequest>()
        val bundlesRequests = mutableListOf<FscpV2DeviceBundlesRequest>()
        val safetyRequests = mutableListOf<FscpV2SafetyNumberRequest>()
        val sendRequests = mutableListOf<FscpV2SendDmRequest>()
        val receiveRequests = mutableListOf<FscpV2ReceiveDmRequest>()
        val previewRequests = mutableListOf<FscpV2ReceiveDmRequest>()
        val retryRequests = mutableListOf<FscpV2SendRetryRequest>()
        val approvalRequests = mutableListOf<FscpV2SignDeviceApprovalRequest>()

        override suspend fun resolve(
            request: FscpResolveRequest,
        ): FscpOutcome<FscpBootstrapEventDto> {
            order += "resolve"
            resolveRequests += request
            resolveGate?.await()
            resolveThrows?.let { throw it }
            return resolveResult
        }

        override suspend fun syncOnLogin(
            request: FscpSyncOnLoginRequest,
        ): FscpOutcome<FscpBootstrapEventDto> {
            order += "syncOnLogin"
            syncRequests += request
            return syncResult
        }

        override suspend fun clearMaterial(request: FscpMaterialRequest): FscpOutcome<Unit> {
            order += "clearMaterial"
            return clearResult
        }

        override suspend fun restoreKeyBackup(
            request: FscpV2RestoreKeyBackupRequest,
        ): FscpOutcome<FscpV2BackupOutcomeDto> {
            order += "restore"
            restoreRequests += request
            return restoreResult
        }

        override suspend fun rotateKeyBackupPassphrase(
            request: FscpV2RotateKeyBackupPassphraseRequest,
        ): FscpOutcome<FscpV2BackupOutcomeDto> {
            order += "rotate"
            rotateRequests += request
            return rotateResult
        }

        override suspend fun bootstrapEpoch(
            request: FscpV2BootstrapEpochRequest,
        ): FscpOutcome<FscpV2BootstrapOutcomeDto> {
            order += "bootstrapEpoch"
            bootstrapEpochRequests += request
            return bootstrapEpochResult
        }

        override suspend fun bootstrapEpochWithPassword(
            request: FscpV2BootstrapEpochWithPasswordRequest,
        ): FscpOutcome<FscpV2BootstrapOutcomeDto> {
            order += "bootstrap"
            bootstrapRequests += request
            return bootstrapResult
        }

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

        override suspend fun applyD2dEnvelope(
            request: FscpV2ApplyD2dEnvelopeRequest,
        ): FscpOutcome<FscpV2D2dAppliedDto> {
            order += "applyD2dEnvelope"
            applyD2dRequests += request
            return applyD2dResult
        }

        override suspend fun establishOutbound(
            request: FscpV2EstablishOutboundRequest,
        ): FscpOutcome<FscpV2SessionDto> {
            order += "establishOutbound"
            establishRequests += request
            return establishResult
        }

        override suspend fun safetyNumber(
            request: FscpV2SafetyNumberRequest,
        ): FscpOutcome<FscpV2SafetyNumberDto> {
            order += "safetyNumber"
            safetyRequests += request
            return safetyResult
        }

        override suspend fun sendDm(request: FscpV2SendDmRequest): FscpOutcome<FscpV2SentDto> {
            order += "sendDm"
            sendRequests += request
            return sendResult
        }

        override suspend fun receiveDm(
            request: FscpV2ReceiveDmRequest,
        ): FscpOutcome<FscpV2ReceivedDto> {
            order += "receiveDm"
            receiveRequests += request
            return receiveResult
        }

        override suspend fun receiveDmPreview(
            request: FscpV2ReceiveDmRequest,
        ): FscpOutcome<FscpV2ReceivedDto> {
            order += "receiveDmPreview"
            previewRequests += request
            return previewResult
        }

        override suspend fun sendRetry(
            request: FscpV2SendRetryRequest,
        ): FscpOutcome<FscpV2SendRetryDto> {
            order += "sendRetry"
            retryRequests += request
            return retryResults.removeFirstOrNull() ?: FscpOutcome.Unavailable
        }

        override suspend fun signDeviceApproval(
            request: FscpV2SignDeviceApprovalRequest,
        ): FscpOutcome<FscpV2DeviceApprovalDto> {
            order += "signDeviceApproval"
            approvalRequests += request
            return approvalResult
        }
    }

    private fun bootstrapEvent(status: BridgeFscpBootstrapStatus) = FscpBootstrapEventDto(
        requestId = 1L,
        bootstrap = FscpBootstrapResultDto(
            status = status,
            hasLocalMaterial = status == BridgeFscpBootstrapStatus.Ready,
            localPubKey = null,
            serverPubKey = null,
            pendingOperation = null,
            failure = null,
        ),
        backupUploaded = null,
        backupSkippedReason = null,
        attempts = null,
    )

    private fun backupDto(
        status: FscpV2BackupOutcomeStatus,
        code: FscpV2BackupOutcomeCode? = null,
        epochsApplied: Long? = null,
        backupRevision: Long? = null,
    ) = FscpV2BackupOutcomeDto(
        backupRevision = backupRevision,
        code = code,
        epochsApplied = epochsApplied,
        ownerUserUuid = owner,
        requestId = 1L,
        status = status,
    )

    private fun bootstrapOutcomeDto(
        status: FscpV2BootstrapStatus,
        code: FscpV2BootstrapOutcomeCode? = null,
        newKeyEpochId: String? = null,
    ) = FscpV2BootstrapOutcomeDto(
        code = code,
        newKeyEpochId = newKeyEpochId,
        ownerUserUuid = owner,
        requestId = 1L,
        status = status,
    )

    private fun bundlesDto(
        active: JsonObject = buildJsonObject {},
        pending: JsonObject = buildJsonObject {},
    ) = FscpV2DeviceBundlesDto(
        requestId = 1L,
        pendingBundle = pending,
        activeBundle = active,
    )

    private fun bundleJson(
        userUuid: String = peer,
        epochId: String = epoch,
    ): JsonObject {
        val ed = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32) { 1 })
        val ml = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(1952) { 2 })
        return buildJsonObject {
            put("userUuid", userUuid)
            put("keyEpochId", epochId)
            putJsonObject("accountIdentity") {
                put("ed25519PublicKeyBase64Url", ed)
                put("mlDsa65PublicKeyBase64Url", ml)
            }
        }
    }

    private fun wireOf(obj: JsonObject): String =
        "fscp2:" + Base64.getUrlEncoder().withoutPadding()
            .encodeToString(obj.toString().toByteArray(Charsets.UTF_8))

    private fun factsWire(marker: String = ""): String = wireOf(
        buildJsonObject {
            put("senderUserUuid", peer)
            put("senderDeviceUuid", device)
            if (marker.isNotEmpty()) put("marker", marker)
        },
    )

    private fun safetyWire(): String = wireOf(
        buildJsonObject {
            put("senderUserUuid", peer)
            put("senderDeviceKeyBundle", bundleJson())
        },
    )

    private fun receivedDto(
        outcome: FscpV2ReceiveOutcome,
        plaintext: String? = null,
    ) = FscpV2ReceivedDto(
        requestId = 1L,
        outcome = outcome,
        plaintextJson = plaintext,
        rejection = null,
        identityVerdict = null,
        senderIdentity = null,
    )

    private fun bootstrapRequest() = FscpV2BootstrapEpochWithPasswordRequest(
        accountPassword = "new-pass",
        accountRecoverySessionId = null,
        accountState = FscpV2BootstrapFlowState.NotInitialized,
        backupKeyId = "backup-1",
        createdAt = "2025-12-20T12:00:00.000Z",
        deviceUuid = device,
        idempotencyKey = "idem-1",
        newKeyEpochId = epoch,
        oneTimePreKeyIds = listOf("otk-1"),
        ownerUserUuid = owner,
        signedPreKeyId = "spk-1",
        updatedAt = "2025-12-20T12:00:00.000Z",
        uxConfirmationId = "confirm-1",
    )

    private fun sendDmRequest(messageUuid: String = "m1") = FscpV2SendDmRequest(
        ownerUserUuid = owner,
        conversationUuid = conversation,
        keyEpochId = epoch,
        messageUuid = messageUuid,
        messageKeyId = messageUuid,
        senderUserUuid = owner,
        senderDeviceUuid = device,
        createdAt = "2025-12-20T12:00:00.000Z",
        plaintext = buildJsonObject {},
        recipients = emptyList(),
        senderDeviceKeyBundle = null,
        frankTagBase64Url = null,
        senderDevices = emptyList(),
        receiverDevices = emptyList(),
        senderOtherEpochDevices = emptyList(),
    )

    private fun approvalRequest(
        status: FscpV2DeviceApproverStatus = FscpV2DeviceApproverStatus.Active,
    ) = FscpV2SignDeviceApprovalRequest(
        approvingDeviceStatus = status,
        approvingDeviceUuid = device,
        keyEpochId = epoch,
        newDeviceKeyId = "new-device-key",
        newDeviceSigningEd25519PublicKeyBase64Url = "ed",
        newDeviceSigningMlDsa65PublicKeyBase64Url = "ml",
        newDeviceUuid = "00000000-0000-4000-8000-000000000592",
        ownerUserUuid = owner,
    )

    private fun controller(
        gateway: FakeGateway,
        ownerProvider: suspend () -> String? = { owner },
        events: Flow<FfiEvent>? = null,
        scope: CoroutineScope? = null,
        sleep: suspend (Long) -> Unit = {},
        sendPlanner: FscpSendRequestPlanner? = null,
        historyBackup: FscpV2HistoryBackupSession? = null,
    ) = FscpController.forTest(
        gateway = gateway,
        events = events,
        scope = scope,
        ownerProvider = ownerProvider,
        sleep = sleep,
        sendPlanner = sendPlanner,
        historyBackup = historyBackup,
    )

    private class HistoryTransport : FscpV2Transport {
        val requests = mutableListOf<Triple<BridgeHttpMethod, String, JsonElement?>>()
        var responder: (BridgeHttpMethod) -> FscpV2HttpResponse = { FscpV2HttpResponse(404, null) }

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            requests += Triple(method, pathAndQuery, body)
            return responder(method)
        }
    }

    private val historyKdf = FscpHistoryBackupKdf(
        name = "argon2id",
        memoryKiB = 65_536,
        iterations = 3,
        parallelism = 1,
        saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 7 }),
    )
    private val historyKey = ByteArray(32) { 9 }
    private val historyMaterial = FscpHistoryBackupKeyMaterial(
        keyBase64Url = fscpHistoryBase64Url(historyKey),
        kdf = historyKdf,
    )

    private fun historySession(
        transport: HistoryTransport,
        material: FscpHistoryBackupKeyMaterial = historyMaterial,
    ): FscpV2HistoryBackupSession = FscpV2HistoryBackupSession(
        transport = transport,
        getPassword = { null },
        getDeviceUuid = { device },
        keyStore = object : FscpV2HistoryBackupKeyStore {
            override fun load(ownerUserUuid: String): FscpHistoryBackupKeyMaterial = material
            override fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial) {}
            override fun clear(ownerUserUuid: String) {}
            override fun clearAll() {}
        },
        getPrimaryKeyEpochId = { epoch },
        scope = CoroutineScope(Dispatchers.Unconfined),
        now = { "2025-12-20T12:00:00.000Z" },
        nowMs = { 1L },
        flushDelayMs = 0L,
    )

    private fun imagePlaintext(): JsonObject = buildJsonObject {
        put("type", "blocks")
        put("version", 2)
        put(
            "blocks",
            buildJsonArray {
                add(
                    buildJsonObject {
                        put("kind", "image")
                        put("assetUuid", "01a2bc65-862d-7273-a383-c99e75d4a77a")
                        put("contentType", "image/x-flora-frc-i")
                        put(
                            "encryption",
                            buildJsonObject {
                                put("version", 2)
                                put("algorithm", "xchacha20-poly1305-stream")
                                put("keyBase64Url", "aMbdu1a1h548v7ZXc_bqMGHOXu1EBRmVLDX7RiFbPs4")
                                put("headerBase64Url", "AHQYm23Jl1wn4Zy165Cp8OOqUCMBf0VM")
                                put("chunkSize", 65536)
                                put("size", 66)
                            },
                        )
                    },
                )
            },
        )
        put("clientCreatedAt", "2025-12-20T12:00:00.000Z")
    }

    private fun historyRecord(
        entries: List<FscpHistoryBackupEntry>,
        revision: Long = 1L,
    ): FscpHistoryBackupRecord = sealHistoryBackupRecordV2(
        plaintext = FscpHistoryBackupPlaintext(
            version = 2,
            userUuid = owner,
            primaryKeyEpochId = epoch,
            entries = entries,
        ),
        key = historyKey,
        historyRevision = revision,
        historyBackupKeyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
        createdAt = "2025-12-20T12:00:00.000Z",
        updatedAt = "2025-12-20T12:00:00.000Z",
        kdf = historyKdf,
        nonce = ByteArray(24) { 5 },
    )

    @Test
    fun `unlock rejects blank password without any command`() = runBlocking {
        val gateway = FakeGateway()
        val controller = controller(gateway)
        assertEquals(FscpUnlockUiState.Idle, controller.unlockWithPassword("  "))
        assertTrue(gateway.syncRequests.isEmpty())
    }

    @Test
    fun `unlock success and wrong password never keep the password in state`() = runBlocking {
        val gateway = FakeGateway()
        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.WrongPassword))
        val controller = controller(gateway)
        val wrong = controller.unlockWithPassword("secret-pass")
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.wrong_password", retryable = true),
            wrong,
        )
        assertEquals(FscpBootstrapStatus.WRONG_PASSWORD, controller.state.value.status)
        assertEquals("secret-pass", gateway.syncRequests.single().accountPassword)
        assertEquals(true, gateway.syncRequests.single().skipKeyBackupUpload)
        assertEquals(true, gateway.syncRequests.single().preferBackupOverLocal)
        assertEquals(true, gateway.syncRequests.single().forceRestoreFromBackupOnLogin)
        assertFalse(gateway.syncRequests.single().autoPublishOnMismatch)
        assertFalse(gateway.syncRequests.single().authoritativeOverwrite)

        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        val ok = controller.unlockWithPassword("secret-pass-2")
        assertEquals(FscpUnlockUiState.Success, ok)
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertFalse(controller.state.value.toString().contains("secret-pass"))
    }

    @Test
    fun `unlock maps host error cancellation and missing owner`() = runBlocking {
        val gateway = FakeGateway()
        gateway.syncResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host down")
        val controller = controller(gateway)
        assertEquals("mobile.chat.unlock.network_error", controller.unlockWithPassword("pw").messageKeyOrNull())
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.state.value.status)

        gateway.syncResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "fscp")
        assertEquals("mobile.chat.unlock.failed", controller.unlockWithPassword("pw").messageKeyOrNull())

        gateway.syncResult = FscpOutcome.Cancelled
        assertEquals(FscpUnlockUiState.Idle, controller.unlockWithPassword("pw"))
        assertEquals(FscpUnlockUiState.Idle, controller.state.value.unlock)

        val noOwnerGateway = FakeGateway()
        val noOwner = controller(noOwnerGateway, ownerProvider = { null })
        val noUser = noOwner.unlockWithPassword("pw")
        assertEquals(FscpUnlockUiState.Error("mobile.chat.unlock.no_user", retryable = false), noUser)
        assertTrue(noOwnerGateway.syncRequests.isEmpty())
    }

    private fun FscpUnlockUiState.messageKeyOrNull(): String? =
        (this as? FscpUnlockUiState.Error)?.messageKey

    @Test
    fun `key mismatch unlock clears local material before syncing`() = runBlocking {
        val gateway = FakeGateway()
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.KeyMismatch))
        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        val controller = controller(gateway)
        assertEquals(FscpBootstrapStatus.KEY_MISMATCH, controller.refreshBootstrapState())
        assertEquals(FscpUnlockUiState.Success, controller.unlockWithPassword("pw"))
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertEquals(listOf("resolve", "deviceBundles", "clearMaterial", "syncOnLogin"), gateway.order)
    }

    @Test
    fun `refreshBootstrapState reads resolve and device bundle provisioning`() = runBlocking {
        val gateway = FakeGateway()
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        gateway.bundlesResult = FscpOutcome.Completed(
            bundlesDto(active = buildJsonObject { put("deviceUuid", device) }),
        )
        val controller = controller(gateway)
        assertEquals(FscpBootstrapStatus.READY, controller.refreshBootstrapState())
        assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
        assertNull(gateway.resolveRequests.single().accountPassword)
        assertEquals(owner, gateway.resolveRequests.single().ownerUserUuid)
        assertEquals(owner, gateway.bundlesRequests.single().ownerUserUuid)

        gateway.bundlesResult = FscpOutcome.Completed(
            bundlesDto(pending = buildJsonObject { put("deviceUuid", device) }),
        )
        controller.refreshBootstrapState()
        assertEquals(FscpProvisioningState.Pending, controller.state.value.provisioning)

        val badGateway = FakeGateway()
        badGateway.resolveResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host")
        val bad = controller(badGateway)
        assertEquals(FscpBootstrapStatus.TRANSIENT_ERROR, bad.refreshBootstrapState())
    }

    @Test
    fun `restore key backup maps outcomes without storing password`() = runBlocking {
        val gateway = FakeGateway()
        gateway.restoreResult = FscpOutcome.Completed(
            backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
        )
        val controller = controller(gateway)
        val ok = controller.restoreKeyBackup(owner, epoch, "backup-pass")
        assertEquals(FscpBackupUiState.Restored(2L), ok)
        assertEquals(FscpUnlockUiState.Success, controller.state.value.unlock)
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertEquals("backup-pass", gateway.restoreRequests.single().password)
        assertEquals(epoch, gateway.restoreRequests.single().primaryKeyEpochId)
        assertFalse(controller.state.value.toString().contains("backup-pass"))

        gateway.restoreResult = FscpOutcome.Completed(
            backupDto(FscpV2BackupOutcomeStatus.Rejected, code = FscpV2BackupOutcomeCode.Unreadable),
        )
        val wrong = controller.restoreKeyBackup(owner, epoch, "bad-pass")
        assertEquals(
            FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
            wrong,
        )
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.state.value.status)
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_unreadable", retryable = true),
            controller.state.value.unlock,
        )

        val calls = gateway.restoreRequests.size
        val invalid = controller.restoreKeyBackup(" ", epoch, "x")
        assertEquals(FscpBackupUiState.Rejected("params", "mobile.chat.unlock.failed"), invalid)
        assertEquals(calls, gateway.restoreRequests.size)
    }

    @Test
    fun `rotate passphrase maps rotated and validates params`() = runBlocking {
        val gateway = FakeGateway()
        gateway.rotateResult = FscpOutcome.Completed(
            backupDto(FscpV2BackupOutcomeStatus.Rotated, backupRevision = 4L),
        )
        val controller = controller(gateway)
        val rotated = controller.rotateKeyBackupPassphrase(
            ownerUserUuid = owner,
            oldPassword = "old-pass",
            newPassword = "new-pass",
            updatedAt = "2025-12-20T12:00:00.000Z",
        )
        assertEquals(FscpBackupUiState.Rotated(4L), rotated)
        assertEquals("old-pass", gateway.rotateRequests.single().oldPassword)
        assertEquals("new-pass", gateway.rotateRequests.single().newPassword)
        assertFalse(controller.state.value.toString().contains("pass"))

        val invalid = controller.rotateKeyBackupPassphrase(owner, "old", " ", "2025-12-20T12:00:00.000Z")
        assertEquals(FscpBackupUiState.Rejected("params", "mobile.chat.unlock.failed"), invalid)
        assertEquals(1, gateway.rotateRequests.size)
    }

    @Test
    fun `bootstrap with password maps bootstrapped and rejected`() = runBlocking {
        val gateway = FakeGateway()
        gateway.bootstrapResult = FscpOutcome.Completed(
            bootstrapOutcomeDto(
                status = FscpV2BootstrapStatus.Bootstrapped,
                newKeyEpochId = "epoch-new",
            ),
        )
        val controller = controller(gateway)
        val ok = controller.bootstrapEpochWithPassword(bootstrapRequest())
        assertEquals(FscpBootstrapOutcomeUi.Bootstrapped("epoch-new"), ok)
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertEquals("new-pass", gateway.bootstrapRequests.single().accountPassword)
        assertFalse(controller.state.value.toString().contains("new-pass"))

        gateway.bootstrapResult = FscpOutcome.Completed(
            bootstrapOutcomeDto(
                status = FscpV2BootstrapStatus.Rejected,
                code = FscpV2BootstrapOutcomeCode.StepUpRequired,
            ),
        )
        val rejected = controller.bootstrapEpochWithPassword(bootstrapRequest())
        assertEquals(
            FscpBootstrapOutcomeUi.Rejected("stepUpRequired", "mobile.chat.unlock.failed"),
            rejected,
        )
        assertEquals(
            FscpBackupUiState.Rejected("stepUpRequired", "mobile.chat.unlock.failed"),
            controller.state.value.backup,
        )
    }

    @Test
    fun `receive wire opens plaintext text and queues rebind warnings`() = runBlocking {
        val gateway = FakeGateway()
        gateway.receiveResult = FscpOutcome.Completed(
            receivedDto(
                outcome = FscpV2ReceiveOutcome.Opened,
                plaintext = fscpTextPlaintextJson("hi", "2025-12-20T12:00:00.000Z").toString(),
            ),
        )
        val controller = controller(gateway)
        val wire = factsWire()
        val opened = controller.receiveWire(owner, wire, nowUnixSeconds = 50L)
        assertTrue(opened is FscpReceiveUiOutcome.Opened)
        assertEquals("hi", (opened as FscpReceiveUiOutcome.Opened).text)
        assertEquals(peer, opened.senderUserUuid)
        assertEquals(device, opened.senderDeviceUuid)
        assertEquals(50L, gateway.receiveRequests.single().receivedAtUnixSeconds)
        assertFalse(controller.state.value.toString().contains("hi"))

        gateway.receiveResult = FscpOutcome.Rejected(FfiAbi.FSCP_IDENTITY_REBIND, "rebind")
        val rebind = controller.receiveWire(owner, factsWire("rebind"), peerUserUuid = peer)
        assertEquals(FscpReceiveUiOutcome.Rebind, rebind)
        val warning = controller.state.value.identityWarnings.single()
        assertEquals(peer, warning.peerUserUuid)
        assertEquals(device, warning.senderDeviceUuid)
        assertEquals(FscpIdentityWarningKind.REBIND, warning.kind)

        val calls = gateway.receiveRequests.size
        assertEquals(FscpReceiveUiOutcome.Failed, controller.receiveWire(owner, "plain"))
        assertEquals(FscpReceiveUiOutcome.Unavailable, controller.receiveWire(" ", wire))
        assertEquals(calls, gateway.receiveRequests.size)
    }

    @Test
    fun `receive wire exposes image blocks and image-only preview state`() = runBlocking {
        val gateway = FakeGateway()
        val plaintext = imagePlaintext().toString()
        gateway.receiveResult = FscpOutcome.Completed(
            receivedDto(outcome = FscpV2ReceiveOutcome.Opened, plaintext = plaintext),
        )
        val controller = controller(gateway)
        val opened = controller.receiveWire(owner, factsWire(), nowUnixSeconds = 50L)
        assertTrue(opened is FscpReceiveUiOutcome.Opened)
        opened as FscpReceiveUiOutcome.Opened
        assertNull(opened.text)
        val image = opened.images.single()
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", image.assetUuid)
        assertEquals("image/x-flora-frc-i", image.contentType)
        val encryption = image.encryption
        assertTrue(encryption is FscpMediaEncryption.XChaCha20StreamV2)
        assertEquals(66L, (encryption as FscpMediaEncryption.XChaCha20StreamV2).size)

        gateway.previewResult = FscpOutcome.Completed(
            receivedDto(outcome = FscpV2ReceiveOutcome.Opened, plaintext = plaintext),
        )
        assertEquals(FscpPreviewUiState.Media, controller.loadPreview(owner, factsWire()))
        assertEquals(FscpPreviewStatus.READY, controller.state.value.preview)
    }

    @Test
    fun `receive wire opens v2 image block stripped of display fields`() = runBlocking {
        val gateway = FakeGateway()
        val wirePlaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "image")
                            put("assetUuid", "01a2bc65-862d-7273-a383-c99e75d4a77a")
                            put(
                                "encryption",
                                buildJsonObject {
                                    put("version", 2)
                                    put("algorithm", "xchacha20-poly1305-stream")
                                    put("keyBase64Url", "aMbdu1a1h548v7ZXc_bqMGHOXu1EBRmVLDX7RiFbPs4")
                                    put("headerBase64Url", "AHQYm23Jl1wn4Zy165Cp8OOqUCMBf0VM")
                                    put("chunkSize", 65536)
                                    put("size", 66)
                                },
                            )
                        },
                    )
                },
            )
            put("clientCreatedAt", "2025-12-20T12:00:00.000Z")
        }.toString()
        gateway.receiveResult = FscpOutcome.Completed(
            receivedDto(outcome = FscpV2ReceiveOutcome.Opened, plaintext = wirePlaintext),
        )
        val controller = controller(gateway)
        val opened = controller.receiveWire(owner, factsWire(), nowUnixSeconds = 50L)
        assertTrue(opened is FscpReceiveUiOutcome.Opened)
        opened as FscpReceiveUiOutcome.Opened
        assertNull(opened.text)
        val image = opened.images.single()
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", image.assetUuid)
        assertEquals("image/x-flora-frc-i", image.contentType)
        assertTrue(image.encryption is FscpMediaEncryption.XChaCha20StreamV2)
    }

    @Test
    fun `load preview returns text to caller and keeps only status in state`() = runBlocking {
        val gateway = FakeGateway()
        gateway.previewResult = FscpOutcome.Completed(
            receivedDto(
                outcome = FscpV2ReceiveOutcome.Opened,
                plaintext = fscpTextPlaintextJson("preview-text", "2025-12-20T12:00:00.000Z").toString(),
            ),
        )
        val controller = controller(gateway)
        val state = controller.loadPreview(owner, factsWire())
        assertEquals(FscpPreviewUiState.Ready("preview-text"), state)
        assertEquals(FscpPreviewStatus.READY, controller.state.value.preview)
        assertFalse(controller.state.value.toString().contains("preview-text"))
        assertEquals("preview-text", (state as FscpPreviewUiState.Ready).text)

        assertEquals(FscpPreviewUiState.Passthrough, controller.loadPreview(owner, "plain"))
        assertEquals(FscpPreviewStatus.PASSTHROUGH, controller.state.value.preview)

        gateway.previewResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "x")
        assertEquals(FscpPreviewUiState.Failed, controller.loadPreview(owner, factsWire("failed")))
        assertEquals(FscpPreviewStatus.FAILED, controller.state.value.preview)

        gateway.previewResult = FscpOutcome.Unavailable
        assertEquals(FscpPreviewUiState.Unavailable, controller.loadPreview(owner, factsWire("unavailable")))
        assertEquals(FscpPreviewStatus.UNAVAILABLE, controller.state.value.preview)
    }

    @Test
    fun `open safety derives identities from peer wire and active bundle`() = runBlocking {
        val gateway = FakeGateway()
        gateway.bundlesResult = FscpOutcome.Completed(bundlesDto(active = bundleJson(peer, epoch)))
        gateway.safetyResult = FscpOutcome.Completed(FscpV2SafetyNumberDto(requestId = 1L, safetyNumber = hex))
        val controller = controller(gateway)
        val ready = controller.openSafety(
            conversationUuid = conversation,
            ownIdentity = null,
            peerIdentity = null,
            peerWire = safetyWire(),
        )
        assertTrue(ready is ThreadSafetyViewState.Ready)
        val readyState = ready as ThreadSafetyViewState.Ready
        assertEquals(16, readyState.groups.split(" ").size)
        assertEquals(ThreadSafetyStatus.NEW, readyState.status)
        assertFalse(readyState.verified)
        assertEquals(1, gateway.safetyRequests.size)
        assertEquals(peer, gateway.safetyRequests.single().first.userUuid)
        assertEquals(peer, gateway.safetyRequests.single().second.userUuid)
        assertEquals(conversation, gateway.safetyRequests.single().conversationUuid)

        val verified = controller.verifySafety() as ThreadSafetyViewState.Ready
        assertEquals(ThreadSafetyStatus.UNCHANGED, verified.status)
        assertTrue(verified.verified)
        assertEquals(verified, controller.state.value.safety)

        assertEquals(
            ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.PARAMS),
            controller.openSafety(conversation, null, null, peerWire = " "),
        )
        assertEquals(
            ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.PEER_IDENTITY),
            controller.openSafety(conversation, null, null, peerWire = factsWire()),
        )
        gateway.bundlesResult = FscpOutcome.Completed(bundlesDto())
        assertEquals(
            ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY),
            controller.openSafety(conversation, null, null, peerWire = safetyWire()),
        )
        gateway.bundlesResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host")
        assertEquals(
            ThreadSafetyViewState.Error,
            controller.openSafety(conversation, null, null, peerWire = safetyWire()),
        )
        gateway.bundlesResult = FscpOutcome.Completed(bundlesDto(active = bundleJson(peer, epoch)))
        gateway.safetyResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "bad")
        assertEquals(
            ThreadSafetyViewState.Error,
            controller.openSafety(conversation, null, null, peerWire = safetyWire()),
        )
    }

    @Test
    fun `send text without planner fails into retry state`() = runBlocking {
        val gateway = FakeGateway()
        val controller = controller(gateway)
        val state = controller.sendText(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            text = "hello",
            messageUuid = "m1",
            messageKeyId = "m1",
            clientCreatedAt = "2025-12-20T12:00:00.000Z",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Failed("m1", "fscp.v2.unavailable", "mobile.chat.send.retry_failed"), state)
        assertEquals(state, controller.state.value.send)
        assertTrue(gateway.sendRequests.isEmpty())
    }

    @Test
    fun `send text with v2 planner composes request and uploads the wire`() = runBlocking {
        val peerDevice = "77777777-7777-4777-8777-777777777777"
        val peerEpoch = "88888888-8888-4888-8888-888888888888"
        val gateway = FakeGateway().apply {
            bundlesResult = FscpOutcome.Completed(
                bundlesDto(active = fscpV2ActiveBundleJson(owner, device, epoch)),
            )
            establishResult = FscpOutcome.Completed(
                FscpV2SessionDto(requestId = 1L, sessionId = "session-1", handshake = null),
            )
            sendResult = FscpOutcome.Completed(
                FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = "fscp2:wire"),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.ClearStored,
                        code = null,
                        messageUuid = "m1",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListHandler = { user ->
                when (user) {
                    owner -> FscpV2DeviceListRead.Ok(
                        epoch,
                        listOf(FscpV2DeviceRef(device, "device-key-id")),
                    )
                    peer -> FscpV2DeviceListRead.Ok(
                        peerEpoch,
                        listOf(FscpV2DeviceRef(peerDevice, "peer-key-id")),
                    )
                    else -> FscpV2DeviceListRead.Failed(404, "not_found")
                }
            }
            leaseHandler = { request ->
                FscpV2PreKeyLeaseResult.Ok(
                    deviceKeyBundle = buildJsonObject {
                        put("userUuid", request.recipientUserUuid)
                        put("deviceUuid", request.recipientDeviceUuid)
                        put("keyEpochId", peerEpoch)
                        put("deviceKeyId", request.recipientDeviceKeyId)
                    },
                    lease = FscpV2PreKeyLeaseDescriptor(
                        leaseId = "lease-1",
                        reservedByDeviceUuid = device,
                        expiresAt = "2026-12-26T12:05:00.000Z",
                        preKeyId = "opk-1",
                    ),
                )
            }
        }
        val planner = FscpV2SendPlanner(
            commands = gateway,
            api = api,
            deviceUuidProvider = { device },
            newIdempotencyKey = { "idem-1" },
            nowMillis = { parseFscpV2IsoUtcMillis("2026-12-26T12:00:00.000Z")!! },
            sessionCache = FscpV2SessionCache(),
        )
        val uploaded = mutableListOf<String>()
        val controller = controller(gateway, sendPlanner = planner)

        val state = controller.sendText(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            text = "hello",
            messageUuid = "m1",
            messageKeyId = "m1",
            clientCreatedAt = "2026-12-26T12:00:00.000Z",
            uploadWire = { wire ->
                uploaded += wire
                FscpSendAttemptOutcome.ACKED
            },
            regeneratedMessageUuid = "m2",
        )

        assertEquals(FscpSendUiState.Sent("m1"), state)
        assertEquals(listOf("fscp2:wire"), uploaded)
        assertEquals(1, gateway.establishRequests.size)
        assertEquals("opk-1", gateway.establishRequests.single().recipientOneTimePreKeyId)
        val request = gateway.sendRequests.single()
        assertEquals(owner, request.ownerUserUuid)
        assertEquals(device, request.senderDeviceUuid)
        val recipient = request.recipients.single()
        assertEquals(peer, recipient.userUuid)
        assertEquals(peerDevice, recipient.deviceUuid)
        assertEquals("peer-key-id", recipient.recipientDeviceKeyId)
        assertEquals("session-1", recipient.sessionId)
        assertEquals("hello", fscpPreviewText(request.plaintext.toString()))
    }

    @Test
    fun `sendDm retries the exact stored wire with backoff then acks`() = runBlocking {
        val gateway = FakeGateway()
        val wire = "fscp2:stored-wire"
        gateway.sendResult = FscpOutcome.Completed(FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = wire))
        gateway.retryResults.add(
            FscpOutcome.Completed(
                FscpV2SendRetryDto(
                    requestId = 1L,
                    action = FscpV2SendRetryAction.RetryPersistedWire,
                    code = null,
                    messageUuid = "m1",
                    newMessageUuid = null,
                    wire = wire,
                ),
            ),
        )
        gateway.retryResults.add(
            FscpOutcome.Completed(
                FscpV2SendRetryDto(
                    requestId = 1L,
                    action = FscpV2SendRetryAction.ClearStored,
                    code = null,
                    messageUuid = "m1",
                    newMessageUuid = null,
                    wire = null,
                ),
            ),
        )
        val uploads = mutableListOf<String>()
        val outcomes = ArrayDeque(listOf(
            FscpSendAttemptOutcome.TRANSPORT_FAILURE,
            FscpSendAttemptOutcome.ACKED,
        ))
        val sleeps = mutableListOf<Long>()
        val controller = controller(gateway, sleep = { sleeps += it })
        val state = controller.sendDm(
            request = sendDmRequest(),
            uploadWire = { uploaded ->
                uploads += uploaded
                outcomes.removeFirst()
            },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Sent("m1"), state)
        assertEquals(listOf(wire, wire), uploads)
        assertEquals(listOf(300L), sleeps)
        assertEquals(2, gateway.retryRequests.size)
        assertEquals(FscpV2SendAttemptOutcome.TransportFailure, gateway.retryRequests[0].outcome)
        assertEquals(FscpV2SendAttemptOutcome.Acked, gateway.retryRequests[1].outcome)
        assertEquals("m2", gateway.retryRequests[0].regeneratedMessageUuid)
        assertEquals(owner, gateway.retryRequests[0].ownerUserUuid)
        assertEquals(FscpSendUiState.Sent("m1"), controller.state.value.send)
    }

    @Test
    fun `sendDm rebuilds with fresh uuid when the kernel asks`() = runBlocking {
        val gateway = FakeGateway()
        gateway.sendResult = FscpOutcome.Completed(
            FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = "fscp2:wire"),
        )
        gateway.retryResults.add(
            FscpOutcome.Completed(
                FscpV2SendRetryDto(
                    requestId = 1L,
                    action = FscpV2SendRetryAction.Rebuild,
                    code = null,
                    messageUuid = "m1",
                    newMessageUuid = "m2",
                    wire = null,
                ),
            ),
        )
        val controller = controller(gateway)
        val state = controller.sendDm(
            request = sendDmRequest(),
            uploadWire = { FscpSendAttemptOutcome.REJECTED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Rebuild("m1", "m2"), state)
        assertEquals(1, gateway.retryRequests.size)
        assertEquals(FscpV2SendAttemptOutcome.Rejected, gateway.retryRequests.single().outcome)
    }

    @Test
    fun `retryPendingSend without stored wire fails cleanly`() = runBlocking {
        val gateway = FakeGateway()
        val controller = controller(gateway)
        val state = controller.retryPendingSend(
            ownerUserUuid = owner,
            messageUuid = "missing",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Failed("missing", "no_wire", "mobile.chat.send.retry_failed"), state)
        assertTrue(gateway.retryRequests.isEmpty())
    }

    private fun mediaEncryptionJson() = buildJsonObject {
        put("version", 2)
        put("algorithm", "xchacha20-poly1305-stream")
        put("keyBase64Url", "k")
        put("headerBase64Url", "h")
        put("chunkSize", 65536)
        put("size", 66)
    }

    @Test
    fun `sendMessage plans strict wire plaintext and records local voice display fields`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway().apply {
            sendResult = FscpOutcome.Completed(
                FscpV2SentDto(requestId = 1L, messageUuid = "m-media", wire = "fscp2:media-wire"),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.ClearStored,
                        code = null,
                        messageUuid = "m-media",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
        }
        val createdAt = "2025-12-20T12:00:00.000Z"
        val wirePlaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "01a2bc65-862d-5273-a383-c99e75d4a77a")
                            put("encryption", mediaEncryptionJson())
                        },
                    )
                },
            )
            put("clientCreatedAt", createdAt)
            put("frankingKeyBase64Url", JsonNull)
        }
        val localPlaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "01a2bc65-862d-5273-a383-c99e75d4a77a")
                            put("durationMs", 2345)
                            put("waveform", buildJsonArray { add(JsonPrimitive(0.15)); add(JsonPrimitive(0.5)) })
                            put("contentType", "audio/mp4")
                            put("encryption", mediaEncryptionJson())
                        },
                    )
                },
            )
            put("clientCreatedAt", createdAt)
            put("frankingKeyBase64Url", JsonNull)
        }
        val plannedPlaintexts = mutableListOf<JsonObject>()
        val planner = object : FscpSendRequestPlanner {
            override suspend fun plan(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                text: String,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome = FscpSendPlanOutcome.Failed("unexpected-text-plan")

            override suspend fun planPlaintext(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                plaintext: JsonObject,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome {
                plannedPlaintexts += plaintext
                return FscpSendPlanOutcome.Ready(
                    sendDmRequest(messageUuid).copy(
                        conversationUuid = conversationUuid,
                        messageKeyId = messageKeyId,
                        createdAt = clientCreatedAt,
                        plaintext = plaintext,
                    ),
                )
            }
        }
        var prepareCalls = 0
        val uploads = mutableListOf<String>()
        val controller = controller(gateway, sendPlanner = planner)
        val state = controller.sendMessage(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            messageUuid = "m-media",
            messageKeyId = "m-media-key",
            clientCreatedAt = createdAt,
            uploadWire = { wire ->
                uploads += wire
                FscpSendAttemptOutcome.ACKED
            },
            regeneratedMessageUuid = "m2",
            preparePlaintext = {
                prepareCalls += 1
                FscpOutgoingPlaintext(wire = wirePlaintext, local = localPlaintext)
            },
        )
        assertEquals(FscpSendUiState.Sent("m-media"), state)
        assertEquals(1, prepareCalls)
        assertEquals(listOf(wirePlaintext), plannedPlaintexts)
        assertEquals(listOf("fscp2:media-wire"), uploads)
        val sent = gateway.sendRequests.single()
        assertEquals(wirePlaintext, sent.plaintext)
        assertEquals(conversation, sent.conversationUuid)
        assertEquals("m-media-key", sent.messageKeyId)

        val record = FscpV2OwnPlaintext.read(owner, wire = "fscp2:media-wire")
        assertNotNull(record)
        assertNull(record!!.text)
        val voice = record.voices.single()
        assertEquals(2345L, voice.durationMs)
        assertEquals("audio/mp4", voice.contentType)
        assertEquals(listOf(0.15f, 0.5f), voice.waveform)
    }

    @Test
    fun `sendMessage fails on media preparation failure and retries the stored attempt`() = runBlocking {
        val gateway = FakeGateway().apply {
            sendResult = FscpOutcome.Completed(
                FscpV2SentDto(requestId = 1L, messageUuid = "m-media", wire = "fscp2:media-wire"),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.ClearStored,
                        code = null,
                        messageUuid = "m-media",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
        }
        val createdAt = "2025-12-20T12:00:00.000Z"
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "image")
                            put("assetUuid", "01a2bc65-862d-4273-a383-c99e75d4a77a")
                            put("encryption", mediaEncryptionJson())
                        },
                    )
                },
            )
            put("clientCreatedAt", createdAt)
            put("frankingKeyBase64Url", JsonNull)
        }
        var planned = 0
        val planner = object : FscpSendRequestPlanner {
            override suspend fun plan(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                text: String,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome = FscpSendPlanOutcome.Failed("unexpected-text-plan")

            override suspend fun planPlaintext(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                plaintext: JsonObject,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome {
                planned += 1
                return FscpSendPlanOutcome.Ready(sendDmRequest(messageUuid).copy(plaintext = plaintext))
            }
        }
        var prepareCalls = 0
        var prepared: FscpOutgoingPlaintext? = null
        val controller = controller(gateway, sendPlanner = planner)
        val failed = controller.sendMessage(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            messageUuid = "m-media",
            messageKeyId = "m-media-key",
            clientCreatedAt = createdAt,
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
            preparePlaintext = {
                prepareCalls += 1
                prepared
            },
        )
        assertEquals(
            FscpSendUiState.Failed("m-media", "media", "mobile.chat.send.retry_failed"),
            failed,
        )
        assertEquals(0, planned)
        assertTrue(gateway.sendRequests.isEmpty())

        prepared = FscpOutgoingPlaintext(wire = plaintext)
        val retried = controller.retryPendingSend(
            ownerUserUuid = owner,
            messageUuid = "m-media",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Sent("m-media"), retried)
        assertEquals(2, prepareCalls)
        assertEquals(1, planned)
        assertEquals(plaintext, gateway.sendRequests.single().plaintext)
    }

    @Test
    fun `retryPendingSend re-plans a pre-wire failure and uploads the wire`() = runBlocking {
        val gateway = FakeGateway().apply {
            sendResult = FscpOutcome.Completed(
                FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = "fscp2:wire"),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.ClearStored,
                        code = null,
                        messageUuid = "m1",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
        }
        var planCalls = 0
        val planner = object : FscpSendRequestPlanner {
            override suspend fun plan(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                text: String,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome {
                planCalls += 1
                return if (planCalls == 1) {
                    FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle")
                } else {
                    FscpSendPlanOutcome.Ready(sendDmRequest())
                }
            }
        }
        val controller = controller(gateway, sendPlanner = planner)
        val failed = controller.sendText(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            text = "hello",
            messageUuid = "m1",
            messageKeyId = "m1",
            clientCreatedAt = "2025-12-20T12:00:00.000Z",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(
            FscpSendUiState.Failed(
                "m1",
                "fscp.v2.bundle:own-bundle",
                "mobile.chat.send.retry_failed",
            ),
            failed,
        )
        assertTrue(gateway.sendRequests.isEmpty())

        val uploads = mutableListOf<String>()
        val retried = controller.retryPendingSend(
            ownerUserUuid = owner,
            messageUuid = "m1",
            uploadWire = { wire ->
                uploads += wire
                FscpSendAttemptOutcome.ACKED
            },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Sent("m1"), retried)
        assertEquals(2, planCalls)
        assertEquals(listOf("fscp2:wire"), uploads)
        assertEquals(1, gateway.sendRequests.size)
    }

    @Test
    fun `send to a peer without v2 keys names the cause and stays retryable`() = runBlocking {
        val gateway = FakeGateway()
        var planCalls = 0
        val planner = object : FscpSendRequestPlanner {
            override suspend fun plan(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                text: String,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome {
                planCalls += 1
                return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "no-devices")
            }
        }
        val controller = controller(gateway, sendPlanner = planner)
        val failed = controller.sendText(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            text = "hello",
            messageUuid = "m1",
            messageKeyId = "m1",
            clientCreatedAt = "2025-12-20T12:00:00.000Z",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(
            FscpSendUiState.Failed(
                "m1",
                FSCP_SEND_CODE_PEER_NO_KEYS,
                "mobile.chat.send.peer_no_keys",
            ),
            failed,
        )
        assertTrue(gateway.sendRequests.isEmpty())

        val retried = controller.retryPendingSend(
            ownerUserUuid = owner,
            messageUuid = "m1",
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(failed, retried)
        assertEquals(2, planCalls)
        assertTrue(gateway.sendRequests.isEmpty())
    }

    @Test
    fun `retryPendingSend uploads the stored wire without re-planning`() = runBlocking {
        val wire = "fscp2:stored-wire"
        val gateway = FakeGateway().apply {
            sendResult = FscpOutcome.Completed(
                FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = wire),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.Fail,
                        code = "transport",
                        messageUuid = "m1",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
            retryResults.add(
                FscpOutcome.Completed(
                    FscpV2SendRetryDto(
                        requestId = 1L,
                        action = FscpV2SendRetryAction.ClearStored,
                        code = null,
                        messageUuid = "m1",
                        newMessageUuid = null,
                        wire = null,
                    ),
                ),
            )
        }
        var planCalls = 0
        val planner = object : FscpSendRequestPlanner {
            override suspend fun plan(
                ownerUserUuid: String,
                conversationUuid: String,
                recipientUserUuid: String,
                text: String,
                messageUuid: String,
                messageKeyId: String,
                clientCreatedAt: String,
            ): FscpSendPlanOutcome {
                planCalls += 1
                return FscpSendPlanOutcome.Ready(sendDmRequest())
            }
        }
        val controller = controller(gateway, sendPlanner = planner)
        val failed = controller.sendText(
            conversationUuid = conversation,
            recipientUserUuid = peer,
            text = "hello",
            messageUuid = "m1",
            messageKeyId = "m1",
            clientCreatedAt = "2025-12-20T12:00:00.000Z",
            uploadWire = { FscpSendAttemptOutcome.REJECTED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(
            FscpSendUiState.Failed("m1", "transport", "mobile.chat.send.retry_failed"),
            failed,
        )
        assertEquals(1, planCalls)
        assertEquals(1, gateway.sendRequests.size)

        val uploads = mutableListOf<String>()
        val retried = controller.retryPendingSend(
            ownerUserUuid = owner,
            messageUuid = "m1",
            uploadWire = { uploaded ->
                uploads += uploaded
                FscpSendAttemptOutcome.ACKED
            },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Sent("m1"), retried)
        assertEquals(1, planCalls)
        assertEquals(listOf(wire), uploads)
        assertEquals(1, gateway.sendRequests.size)
    }

    @Test
    fun `sign device approval requires active approver and maps outcomes`() = runBlocking {
        val gateway = FakeGateway()
        gateway.approvalResult = FscpOutcome.Completed(
            FscpV2DeviceApprovalDto(
                approvalMlDsa65SignatureBase64Url = "ml",
                approvalSignatureBase64Url = "ed",
                approvingDeviceUuid = device,
                requestId = 1L,
            ),
        )
        val controller = controller(gateway)
        val refused = controller.signDeviceApproval(
            approvalRequest(FscpV2DeviceApproverStatus.Pending),
        )
        assertTrue(refused is FscpDeviceApprovalUiState.Error)
        assertEquals("approver_not_active", (refused as FscpDeviceApprovalUiState.Error).code)
        assertTrue(gateway.approvalRequests.isEmpty())

        val approved = controller.signDeviceApproval(approvalRequest())
        assertEquals(FscpDeviceApprovalUiState.Approved, approved)
        assertEquals(FscpDeviceApprovalUiState.Approved, controller.state.value.deviceApproval)
        assertEquals(1, gateway.approvalRequests.size)

        gateway.approvalResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host")
        val failed = controller.signDeviceApproval(approvalRequest())
        assertTrue(failed is FscpDeviceApprovalUiState.Error)
    }

    @Test
    fun `event stream updates bootstrap safety and backup state`() = runBlocking {
        val gateway = FakeGateway()
        // Interim frames are dropped until the initial check has its verdict, so this test starts
        // from a controller whose first bootstrap answered.
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        val flow = MutableSharedFlow<FfiEvent>(extraBufferCapacity = 8)
        val scope = CoroutineScope(Dispatchers.Unconfined)
        val controller = controller(gateway, events = flow, scope = scope)
        controller.refreshBootstrapState()
        controller.start()
        controller.start()
        flow.tryEmit(FfiEvent.Fscp(FscpEvent.Bootstrap(bootstrapEvent(BridgeFscpBootstrapStatus.WrongPassword))))
        assertEquals(FscpBootstrapStatus.WRONG_PASSWORD, controller.state.value.status)
        flow.tryEmit(
            FfiEvent.Fscp(
                FscpEvent.V2SafetyNumber(
                    FscpV2SafetyNumberDto(requestId = 1L, safetyNumber = hex),
                ),
            ),
        )
        assertTrue(controller.state.value.safety is ThreadSafetyViewState.Ready)
        flow.tryEmit(
            FfiEvent.Fscp(
                FscpEvent.V2BackupOutcome(
                    backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 1L),
                ),
            ),
        )
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertEquals(FscpBackupUiState.Restored(1L), controller.state.value.backup)
        controller.close()
        scope.cancel()
    }

    @Test
    fun `live controller starts in the initial check without a keys prompt`() = runBlocking {
        val gateway = FakeGateway()
        val controller = controller(gateway)

        val initial = controller.state.value
        assertEquals(false, initial.fixtureMode)
        assertEquals(FscpInitialCheck.CHECKING, initial.initialCheck)
        // The production first frame must not claim that this device has no keys.
        assertNull(fscpListBanner(initial))
        assertNull(fscpThreadBlockedTextKey(initial))
        assertFalse(fscpAutoOpenUnlock(initial))
        assertFalse(fscpEncryptionReady(initial))
        assertTrue(fscpThreadLocked(initial))
        assertTrue(gateway.resolveRequests.isEmpty())

        // Fixtures and explicitly constructed states keep the settled semantics.
        assertEquals(FscpInitialCheck.SETTLED, FscpUiState().initialCheck)
        assertEquals(
            FscpInitialCheck.SETTLED,
            FscpController.fixture(FscpFixtureScenario.LIST_BANNER).state.value.initialCheck,
        )
    }

    @Test
    fun `interim v1 needs restore frame never publishes before the v2 verdict`() = runBlocking {
        val gateway = FakeGateway()
        val gate = CompletableDeferred<Unit>()
        gateway.resolveGate = gate
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        gateway.bundlesResult = FscpOutcome.Completed(
            bundlesDto(active = buildJsonObject { put("deviceUuid", device) }),
        )
        val flow = MutableSharedFlow<FfiEvent>(extraBufferCapacity = 8)
        val scope = CoroutineScope(Dispatchers.Unconfined)
        val controller = controller(gateway, events = flow, scope = scope)
        controller.start()

        val refresh = launch(Dispatchers.Unconfined) { controller.refreshBootstrapState() }
        // The initial refresh is still suspended inside resolve.
        assertTrue(gateway.resolveRequests.isNotEmpty())
        // An interim READY would wrongly unlock the thread once the check settles; a NEEDS_RESTORE
        // would wrongly ask for a password. Neither may publish before the real verdict.
        flow.tryEmit(FfiEvent.Fscp(FscpEvent.Bootstrap(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))))
        flow.tryEmit(
            FfiEvent.Fscp(FscpEvent.Bootstrap(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))),
        )
        flow.tryEmit(
            FfiEvent.Fscp(
                FscpEvent.V2BackupOutcome(
                    backupDto(FscpV2BackupOutcomeStatus.Rejected, code = FscpV2BackupOutcomeCode.Unreadable),
                ),
            ),
        )

        val interim = controller.state.value
        assertEquals(FscpInitialCheck.CHECKING, interim.initialCheck)
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, interim.status)
        assertEquals(FscpBackupUiState.Idle, interim.backup)
        assertNull(fscpListBanner(interim))
        assertNull(fscpThreadBlockedTextKey(interim))
        assertFalse(fscpAutoOpenUnlock(interim))
        assertFalse(fscpEncryptionReady(interim))

        // The real v2 verdict lands and settles the check exactly once.
        gate.complete(Unit)
        refresh.join()

        val settled = controller.state.value
        assertEquals(FscpInitialCheck.SETTLED, settled.initialCheck)
        assertEquals(FscpProvisioningState.Active, settled.provisioning)
        assertTrue(fscpEncryptionReady(settled))
        assertFalse(fscpThreadLocked(settled))
        assertNull(fscpListBanner(settled))
        assertNull(fscpThreadBlockedTextKey(settled))
        controller.close()
        scope.cancel()
    }

    @Test
    fun `failed initial check answers with retry guidance and the retry rechecks`() = runBlocking {
        val gateway = FakeGateway()
        gateway.resolveResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host")
        val controller = controller(gateway)

        assertEquals(FscpBootstrapStatus.TRANSIENT_ERROR, controller.refreshBootstrapState())
        val failed = controller.state.value
        assertEquals(FscpInitialCheck.FAILED, failed.initialCheck)
        assertEquals(
            FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
            fscpListBanner(failed),
        )
        assertEquals("mobile.chat.unlock.network_error", fscpThreadBlockedTextKey(failed))
        assertFalse(fscpAutoOpenUnlock(failed))
        assertFalse(fscpEncryptionReady(failed))
        assertTrue(fscpThreadLocked(failed))

        // The banner action re-runs the whole check and settles it.
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        gateway.bundlesResult = FscpOutcome.Completed(
            bundlesDto(active = buildJsonObject { put("deviceUuid", device) }),
        )
        assertEquals(FscpProvisioningState.Active, controller.retryProvisioning())

        val recovered = controller.state.value
        assertEquals(FscpInitialCheck.SETTLED, recovered.initialCheck)
        assertTrue(fscpEncryptionReady(recovered))
        assertNull(fscpListBanner(recovered))
        assertNull(fscpThreadBlockedTextKey(recovered))
        assertEquals(2, gateway.resolveRequests.size)
    }

    @Test
    fun `initial check funnels exceptions and rethrows cancellation`() = runBlocking {
        val throwing = FakeGateway().apply { resolveThrows = IllegalStateException("boom") }
        val failed = controller(throwing)
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, failed.refreshBootstrapState())
        assertEquals(FscpInitialCheck.FAILED, failed.state.value.initialCheck)
        assertEquals(
            FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
            fscpListBanner(failed.state.value),
        )

        val ownerThrows = controller(FakeGateway(), ownerProvider = { error("owner") })
        ownerThrows.refreshBootstrapState()
        assertEquals(FscpInitialCheck.FAILED, ownerThrows.state.value.initialCheck)

        val cancelled = controller(FakeGateway().apply { resolveThrows = CancellationException("stop") })
        try {
            cancelled.refreshBootstrapState()
            fail("cancellation must reach the caller")
        } catch (_: CancellationException) {
            // Expected: the check settles and the cancellation is rethrown.
        }
        assertEquals(FscpInitialCheck.FAILED, cancelled.state.value.initialCheck)
    }

    @Test
    fun `cancelled check and missing owner settle without a false keys prompt`() = runBlocking {
        val cancelledGateway = FakeGateway()
        cancelledGateway.resolveResult = FscpOutcome.Cancelled
        val cancelled = controller(cancelledGateway)

        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, cancelled.refreshBootstrapState())
        val state = cancelled.state.value
        assertEquals(FscpInitialCheck.FAILED, state.initialCheck)
        assertEquals(
            FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
            fscpListBanner(state),
        )
        assertEquals("mobile.chat.unlock.network_error", fscpThreadBlockedTextKey(state))
        assertFalse(fscpAutoOpenUnlock(state))
        assertTrue(fscpThreadLocked(state))
        // A cancelled resolve never reaches the provisioning probe.
        assertTrue(cancelledGateway.bundlesRequests.isEmpty())

        val noOwnerGateway = FakeGateway()
        val noOwner = controller(noOwnerGateway, ownerProvider = { null })
        noOwner.refreshBootstrapState()

        val noUser = noOwner.state.value
        assertEquals(FscpInitialCheck.NO_USER, noUser.initialCheck)
        assertEquals(FscpBannerUi("mobile.chat.unlock.no_user"), fscpListBanner(noUser))
        assertEquals("mobile.chat.unlock.no_user", fscpThreadBlockedTextKey(noUser))
        assertFalse(fscpAutoOpenUnlock(noUser))
        assertFalse(fscpEncryptionReady(noUser))
        assertTrue(noOwnerGateway.resolveRequests.isEmpty())
    }

    @Test
    fun `transient missing owner is retried before the bootstrap check settles`() = runBlocking {
        val gateway = FakeGateway()
        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        var calls = 0
        val sleeps = mutableListOf<Long>()
        val controller = controller(
            gateway,
            ownerProvider = {
                calls += 1
                if (calls < 3) null else owner
            },
            sleep = { sleeps += it },
        )

        controller.refreshBootstrapState()

        assertEquals(3, calls)
        assertEquals(listOf(200L, 200L), sleeps)
        assertEquals(FscpInitialCheck.SETTLED, controller.state.value.initialCheck)
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(owner, gateway.resolveRequests.single().ownerUserUuid)
    }

    @Test
    fun `missing owner exhaustion stops after bounded retries and settles no user`() = runBlocking {
        val gateway = FakeGateway()
        var calls = 0
        val sleeps = mutableListOf<Long>()
        val controller = controller(
            gateway,
            ownerProvider = {
                calls += 1
                null
            },
            sleep = { sleeps += it },
        )

        controller.refreshBootstrapState()

        assertEquals(3, calls)
        assertEquals(listOf(200L, 200L), sleeps)
        assertEquals(FscpInitialCheck.NO_USER, controller.state.value.initialCheck)
        assertTrue(gateway.resolveRequests.isEmpty())
    }

    @Test
    fun `manual unlock settles the initial check and confirmed failures stay visible`() = runBlocking {
        val gateway = FakeGateway()
        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        val controller = controller(gateway)
        assertEquals(FscpInitialCheck.CHECKING, controller.state.value.initialCheck)

        assertEquals(FscpUnlockUiState.Success, controller.unlockWithPassword("pw"))
        assertEquals(FscpInitialCheck.SETTLED, controller.state.value.initialCheck)
        assertTrue(fscpEncryptionReady(controller.state.value))
        assertNull(fscpListBanner(controller.state.value))

        // A v1 wrong password is a real verdict: the banner returns instead of staying hidden.
        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.WrongPassword))
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.wrong_password", retryable = true),
            controller.unlockWithPassword("pw"),
        )
        assertEquals(FscpInitialCheck.SETTLED, controller.state.value.initialCheck)
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.wrong_password", FscpBannerAction.ENTER_PASSWORD),
            fscpListBanner(controller.state.value),
        )
    }

    @Test
    fun `fixture controller stays local and deterministic`() = runBlocking {
        val controller = FscpController.fixture(FscpFixtureScenario.LIST_BANNER)
        controller.start()
        controller.close()
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.state.value.status)
        assertTrue(controller.state.value.fixtureMode)
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.wrong_password", retryable = true),
            controller.unlockWithPassword("wrong"),
        )
        assertEquals(FscpBootstrapStatus.WRONG_PASSWORD, controller.state.value.status)
        assertEquals(FscpUnlockUiState.Success, controller.unlockWithPassword("right"))
        assertEquals(FscpBootstrapStatus.READY, controller.state.value.status)
        assertFalse(controller.state.value.toString().contains("right"))

        val restore = controller.restoreKeyBackup(owner, epoch, "wrong")
        assertEquals(
            FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
            restore,
        )
        assertEquals(
            FscpBackupUiState.Restored(1L),
            controller.restoreKeyBackup(owner, epoch, "ok"),
        )
        assertEquals(
            FscpBackupUiState.Rotated(2L),
            controller.rotateKeyBackupPassphrase(owner, "old", "new", "2025-12-20T12:00:00.000Z"),
        )
        assertEquals(
            FscpBootstrapOutcomeUi.Bootstrapped(epoch),
            controller.bootstrapEpochWithPassword(bootstrapRequest()),
        )
        assertEquals(FscpPreviewUiState.Decrypting, controller.loadPreview(owner, "fscp2:decrypting-wire"))
        assertEquals(FscpPreviewUiState.Unavailable, controller.loadPreview(owner, "fscp2:other"))
        assertEquals(FscpReceiveUiOutcome.Failed, controller.receiveWire(owner, safetyWire()))
        assertEquals(FscpDeviceApprovalUiState.Approved, controller.signDeviceApproval(approvalRequest()))
        assertEquals(
            FscpSendUiState.Sent("m1"),
            controller.sendText(
                conversationUuid = conversation,
                recipientUserUuid = peer,
                text = "x",
                messageUuid = "m1",
                messageKeyId = "m1",
                clientCreatedAt = "2025-12-20T12:00:00.000Z",
                uploadWire = { FscpSendAttemptOutcome.ACKED },
                regeneratedMessageUuid = "m2",
            ),
        )
        assertEquals(
            FscpSendUiState.Sent("m1"),
            controller.retryPendingSend(
                ownerUserUuid = owner,
                messageUuid = "m1",
                uploadWire = { FscpSendAttemptOutcome.ACKED },
                regeneratedMessageUuid = "m2",
            ),
        )
        assertEquals(
            FscpSendRetryAction.CLEAR_STORED,
            controller.reportSendOutcome(
                ownerUserUuid = owner,
                messageUuid = "m1",
                outcome = FscpSendAttemptOutcome.ACKED,
                regeneratedMessageUuid = "m2",
            )?.action,
        )
    }

    @Test
    fun `fixture scenarios expose deterministic safety warnings and failures`() = runBlocking {
        val warning = FscpController.fixture(FscpFixtureScenario.THREAD_IDENTITY_WARNING)
        assertEquals(1, warning.state.value.identityWarnings.size)
        assertEquals(FscpIdentityWarningKind.REBIND, warning.state.value.identityWarnings.single().kind)
        warning.dismissIdentityWarnings()
        assertTrue(warning.state.value.identityWarnings.isEmpty())

        val safety = FscpController.fixture(FscpFixtureScenario.THREAD_SAFETY_VERIFIED)
        val ready = safety.state.value.safety as ThreadSafetyViewState.Ready
        assertEquals(ThreadSafetyStatus.UNCHANGED, ready.status)
        assertTrue(ready.verified)
        assertNotNull(safety.openSafety(conversation, null, null))

        val states = FscpController.fixture(FscpFixtureScenario.THREAD_STATES)
        val send = states.state.value.send as FscpSendUiState.Failed
        assertEquals("fixture-failed", send.messageUuid)

        assertEquals(DEFAULT_FIXTURE_SCENARIO, fscpScenarioForFixture(social.flora.mobile.shell.FloraShellFixture.Messages))
        assertEquals(
            FscpFixtureScenario.LIST_BANNER,
            fscpScenarioForFixture(social.flora.mobile.shell.FloraShellFixture.MessagesFscpBanner),
        )
        assertEquals(
            FscpFixtureScenario.THREAD_IDENTITY_WARNING,
            fscpScenarioForFixture(social.flora.mobile.shell.FloraShellFixture.MessagesThreadIdentityWarning),
        )
        assertEquals(
            FscpFixtureScenario.THREAD_SAFETY_VERIFIED,
            fscpScenarioForFixture(social.flora.mobile.shell.FloraShellFixture.MessagesThreadSafetyVerified),
        )
    }

    private fun v2Provisioner(
        gateway: FakeGateway,
        api: FakeFscpV2Api,
    ) = FscpV2Provisioner(
        commands = gateway,
        api = api,
        deviceUuidProvider = { device },
        newUuid = fscpV2TestUuidSequence(),
        nowIso = { "2026-12-26T12:00:00.000Z" },
    )

    private fun explicitProvisioner(
        gateway: FakeGateway,
        api: FakeFscpV2Api,
        password: String? = null,
    ) = FscpV2Provisioner(
        commands = gateway,
        api = api,
        deviceUuidProvider = { device },
        passwordProvider = { password },
        newUuid = fscpV2TestUuidSequence(),
        nowIso = { "2026-12-26T12:00:00.000Z" },
    )

    private fun activeBundles(): FscpV2DeviceBundlesDto = bundlesDto(
        pending = fscpV2PendingBundleJson(owner, device, epoch),
        active = fscpV2ActiveBundleJson(owner, device, epoch),
    )

    private fun activeDeviceApi(): FakeFscpV2Api = FakeFscpV2Api().apply {
        deviceListResult = FscpV2DeviceListRead.Ok(
            epoch,
            listOf(FscpV2DeviceRef(device, "device-key-id")),
        )
        deviceBundleResult = FscpV2DeviceBundleRead.Found(
            "active",
            fscpV2ActiveBundleJson(owner, device, epoch),
        )
    }

    private suspend fun awaitHistoryLookup(
        session: FscpV2HistoryBackupSession,
        ownerUserUuid: String,
        wire: String,
        timeoutMs: Long = 5_000L,
    ) {
        val deadline = System.nanoTime() + timeoutMs * 1_000_000L
        while (session.lookup(ownerUserUuid, wire) == null) {
            if (System.nanoTime() >= deadline) {
                fail("history sync did not finish within ${timeoutMs}ms")
            }
            delay(5L)
        }
    }

    /** v2 account whose server-side pending bundle exists but the backup opens under an older password. */
    private fun pendingBackupGateway(): FakeGateway = FakeGateway().apply {
        resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
        bundlesResult = FscpOutcome.Completed(
            bundlesDto(pending = fscpV2PendingBundleJson(owner, device, epoch)),
        )
        restoreResult = FscpOutcome.Completed(
            backupDto(FscpV2BackupOutcomeStatus.Rejected, code = FscpV2BackupOutcomeCode.Unreadable),
        )
    }

    private fun pendingBackupApi(): FakeFscpV2Api = FakeFscpV2Api().apply {
        deviceListResult = FscpV2DeviceListRead.Ok(
            epoch,
            listOf(FscpV2DeviceRef(device, "device-key-id")),
        )
        deviceBundleResult = FscpV2DeviceBundleRead.Found(
            "pending",
            fscpV2PendingBundleJson(owner, device, epoch),
        )
        requireApproval = false
    }

    @Test
    fun `refresh provisions v2 account and unlock completes activation with password`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val pending = fscpV2PendingBundleJson(owner, device, epoch)
            val active = fscpV2ActiveBundleJson(owner, device, epoch)
            val gateway = FakeGateway().apply {
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
                bundlesQueue += FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "no material")
                bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
                bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
                bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
                bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending, active = active))
                materialEnsureResult = FscpOutcome.Completed(
                    FscpV2MaterialStateDto(
                        requestId = 1L,
                        ownerUserUuid = owner,
                        deviceUuid = device,
                        keyEpochId = epoch,
                        deviceKeyId = "device-key-id",
                        hasMaterial = true,
                    ),
                )
                restoreResult = FscpOutcome.Completed(
                    backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
                )
            }
            val api = FakeFscpV2Api().apply {
                deviceListResult = FscpV2DeviceListRead.Ok(
                    epoch,
                    listOf(FscpV2DeviceRef(device, "device-key-id")),
                )
                deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pending)
                requireApproval = false
            }
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, api),
            )

            assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.refreshBootstrapState())
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            assertTrue(gateway.restoreRequests.isEmpty())
            assertEquals(listOf(pending), api.putBundles.map { it.bundle })

            val unlock = controller.unlockWithPassword("account-pass")
            assertEquals(FscpUnlockUiState.Success, unlock)
            assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
            assertFalse(controller.state.value.toString().contains("account-pass"))
            assertEquals("account-pass", gateway.restoreRequests.single().password)
            assertEquals(epoch, gateway.restoreRequests.single().primaryKeyEpochId)
            assertEquals(listOf(pending, active), api.putBundles.map { it.bundle })
            assertTrue(fscpEncryptionReady(controller.state.value))
            assertFalse(fscpThreadLocked(controller.state.value))
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `retryProvisioning re-runs v2 provisioning and records pending then active`() = runBlocking {
        val pending = fscpV2PendingBundleJson(owner, device, epoch)
        val active = fscpV2ActiveBundleJson(owner, device, epoch)
        val sourceDevice = "44444444-4444-4444-8444-444444444444"
        val sourceBundle = fscpV2ActiveBundleJson(owner, sourceDevice, epoch)
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
            bundlesQueue += FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "no material")
            bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
            bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
            bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending))
            bundlesQueue += FscpOutcome.Completed(bundlesDto(pending = pending, active = active))
            materialEnsureResult = FscpOutcome.Completed(
                FscpV2MaterialStateDto(
                    requestId = 1L,
                    ownerUserUuid = owner,
                    deviceUuid = device,
                    keyEpochId = epoch,
                    deviceKeyId = "device-key-id",
                    hasMaterial = true,
                ),
            )
            applyD2dResult = FscpOutcome.Completed(
                FscpV2D2dAppliedDto(
                    epochsApplied = 2L,
                    recoveryRequestId = "recovery-1",
                    requestId = 8L,
                ),
            )
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Ok(
                epoch,
                listOf(FscpV2DeviceRef(device, "device-key-id")),
            )
            requireApproval = true
            recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.NotFound
            deviceBundleHandler = { _, target ->
                if (target == sourceDevice) {
                    FscpV2DeviceBundleRead.Found("active", sourceBundle)
                } else {
                    FscpV2DeviceBundleRead.Found("pending", pending)
                }
            }
        }
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = v2Provisioner(gateway, api),
        )

        controller.refreshBootstrapState()
        assertEquals(FscpProvisioningState.Pending, controller.state.value.provisioning)

        api.recoveryEnvelopeResult = FscpV2RecoveryEnvelopeRead.Found(
            envelope = buildJsonObject { put("ciphertext", "sealed") },
            sourceDeviceUuid = sourceDevice,
            recoveryRequestId = "recovery-1",
            createdAt = "2026-12-26T11:55:00.000Z",
            expiresAt = "2026-12-26T12:05:00.000Z",
            expiresAtUnixSeconds = 1_800_000_000L,
        )
        val next = controller.retryProvisioning()

        assertEquals(FscpProvisioningState.Active, next)
        assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
        assertTrue(fscpEncryptionReady(controller.state.value))
    }

    @Test
    fun `refresh with an unreadable backup keeps the v2 path and never auto-opens v1 restore`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val gateway = pendingBackupGateway()
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, pendingBackupApi()),
            )
            // The login form already proved this password; provisioning has it on hand.
            FscpV2AccountPasswordStore.shared.set(owner, "account-pass")

            assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.refreshBootstrapState())
            val first = controller.state.value
            // The backup is unreadable under the account password; the account must stay on the v2
            // path, so the UI neither auto-opens the legacy v1 restore nor loses the recovery action.
            assertTrue(fscpProvisioningOwnsEncryption(first.provisioning))
            assertFalse(fscpAutoOpenUnlock(first))
            assertEquals(FscpBannerAction.ENTER_PASSWORD, fscpListBanner(first)?.action)
            // The submitted password already failed here: the row names the backup, not a login.
            assertEquals(
                "mobile.chat.unlock.backup_unreadable",
                fscpListBanner(first)?.textKey,
            )
            assertEquals(
                "mobile.chat.unlock.backup_unreadable",
                fscpThreadBlockedTextKey(first),
            )
            // An unreadable backup must never surface as a working, activated device.
            assertFalse(fscpEncryptionReady(first))
            assertFalse(first.provisioning == FscpProvisioningState.Active)
            assertEquals(1, gateway.restoreRequests.size)
            assertEquals("account-pass", gateway.restoreRequests.single().password)
            assertTrue(gateway.syncRequests.isEmpty())
            assertFalse(gateway.order.contains("clearMaterial"))

            // A repeated failure still cannot grant activation.
            repeat(2) {
                controller.refreshBootstrapState()
                val repeated = controller.state.value
                assertTrue(fscpProvisioningOwnsEncryption(repeated.provisioning))
                assertFalse(fscpEncryptionReady(repeated))
                assertFalse(repeated.provisioning == FscpProvisioningState.Active)
                assertFalse(fscpAutoOpenUnlock(repeated))
                assertTrue(gateway.syncRequests.isEmpty())
            }
            assertEquals(3, gateway.restoreRequests.size)
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `manual unlock after an unreadable refresh activates via v2 restore not v1 sync`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val gateway = pendingBackupGateway()
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, pendingBackupApi()),
            )
            FscpV2AccountPasswordStore.shared.set(owner, "stale-pass")
            controller.refreshBootstrapState()

            // The user now supplies the password that actually opens the backup.
            gateway.restoreResult = FscpOutcome.Completed(
                backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
            )
            val unlock = controller.unlockWithPassword("correct-pass")

            assertEquals(FscpUnlockUiState.Success, unlock)
            assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
            assertTrue(fscpEncryptionReady(controller.state.value))
            // The v2 path restores and activates; it must not fall back to the v1 sync/material wipe.
            assertTrue(gateway.syncRequests.isEmpty())
            assertFalse(gateway.order.contains("clearMaterial"))
            assertEquals("correct-pass", gateway.restoreRequests.last().password)
            assertEquals(epoch, gateway.restoreRequests.last().primaryKeyEpochId)
            assertFalse(controller.state.value.toString().contains("correct-pass"))
            assertFalse(controller.state.value.toString().contains("stale-pass"))
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `failed manual retry keeps the login password and answers with the backup copy`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val gateway = pendingBackupGateway()
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, pendingBackupApi()),
            )
            // The auth form proved this password; provisioning already used it once.
            FscpV2AccountPasswordStore.shared.set(owner, "login-pass")
            controller.refreshBootstrapState()
            assertEquals("login-pass", gateway.restoreRequests.single().password)
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            // An unreadable backup is named as such, not reported as a stale login prompt.
            assertEquals(
                FscpBannerUi("mobile.chat.unlock.backup_unreadable", FscpBannerAction.ENTER_PASSWORD),
                fscpListBanner(controller.state.value),
            )

            val rejected = controller.unlockWithPassword("old-pass")

            assertEquals(
                FscpUnlockUiState.Error("mobile.chat.unlock.backup_unreadable", retryable = true),
                rejected,
            )
            assertEquals("old-pass", gateway.restoreRequests.last().password)
            // The rejected sheet input never replaced the proven login password.
            assertEquals("login-pass", FscpV2AccountPasswordStore.shared.peek(owner))
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            assertEquals(
                FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
                controller.state.value.backup,
            )
            assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, controller.state.value.status)
            assertFalse(fscpEncryptionReady(controller.state.value))
            assertTrue(fscpThreadLocked(controller.state.value))
            assertEquals(
                FscpBannerUi("mobile.chat.unlock.backup_unreadable", FscpBannerAction.ENTER_PASSWORD),
                fscpListBanner(controller.state.value),
            )
            assertEquals(
                "mobile.chat.unlock.backup_unreadable",
                fscpThreadBlockedTextKey(controller.state.value),
            )
            assertTrue(gateway.syncRequests.isEmpty())
            assertFalse(gateway.order.contains("clearMaterial"))
            assertFalse(controller.state.value.toString().contains("old-pass"))
            assertFalse(controller.state.value.toString().contains("login-pass"))

            // The next automatic pass still restores with the login-proven password.
            controller.refreshBootstrapState()
            assertEquals("login-pass", gateway.restoreRequests.last().password)
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `correct manual retry activates and syncs history with the restore-only password`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        FscpV2OwnPlaintext.clear()
        try {
            val pending = fscpV2PendingBundleJson(owner, device, epoch)
            val active = fscpV2ActiveBundleJson(owner, device, epoch)
            val gateway = FakeGateway().apply {
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
                bundlesResult = FscpOutcome.Completed(bundlesDto(pending = pending, active = active))
                restoreResult = FscpOutcome.Completed(
                    backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
                )
            }
            val api = FakeFscpV2Api().apply {
                deviceListResult = FscpV2DeviceListRead.Ok(
                    epoch,
                    listOf(FscpV2DeviceRef(device, "device-key-id")),
                )
                deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pending)
                requireApproval = false
            }
            // The account record is sealed with the key this password derives, so opening it
            // proves the restore-only password reached history.sync as its fallback.
            val material = createHistoryBackupKeyMaterialV2(password = "correct-pass", kdf = historyKdf)
            val historyWire = "fscp2:history-only"
            val stored = sealHistoryBackupRecordV2(
                plaintext = FscpHistoryBackupPlaintext(
                    version = 2,
                    userUuid = owner,
                    primaryKeyEpochId = epoch,
                    entries = listOf(
                        buildHistoryBackupEntryV2(
                            wire = historyWire,
                            plaintext = fscpTextPlaintextJson("from history", "2025-12-20T12:00:00.000Z"),
                            createdAt = "2025-12-20T12:00:00.000Z",
                        ),
                    ),
                ),
                key = fscpHistoryFromBase64Url(material.keyBase64Url),
                historyRevision = 1L,
                historyBackupKeyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
                createdAt = "2025-12-20T12:00:00.000Z",
                updatedAt = "2025-12-20T12:00:00.000Z",
                kdf = historyKdf,
                nonce = ByteArray(24) { 5 },
            )
            val transport = HistoryTransport()
            transport.responder = { method ->
                if (method == BridgeHttpMethod.GET) {
                    FscpV2HttpResponse(200, buildJsonObject { put("historyBackup", stored.toJson()) })
                } else {
                    FscpV2HttpResponse(204, null)
                }
            }
            val session = FscpV2HistoryBackupSession(
                transport = transport,
                getPassword = { null },
                getDeviceUuid = { device },
                getPrimaryKeyEpochId = { epoch },
                scope = CoroutineScope(Dispatchers.Unconfined),
                now = { "2025-12-20T12:00:00.000Z" },
                nowMs = { 1L },
                flushDelayMs = 0L,
            )
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = FscpV2Provisioner(
                    commands = gateway,
                    api = api,
                    deviceUuidProvider = { device },
                    newUuid = fscpV2TestUuidSequence(),
                    nowIso = { "2026-12-26T12:00:00.000Z" },
                    historyBackup = session,
                ),
                historyBackup = session,
            )
            controller.refreshBootstrapState()
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            assertTrue(gateway.restoreRequests.isEmpty())

            val unlock = controller.unlockWithPassword("correct-pass")

            assertEquals(FscpUnlockUiState.Success, unlock)
            assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
            assertEquals("correct-pass", gateway.restoreRequests.last().password)
            assertEquals(epoch, gateway.restoreRequests.last().primaryKeyEpochId)
            assertEquals(listOf(active), api.putBundles.map { it.bundle })
            // Restore-only: the sheet password never lands in the login handoff.
            assertNull(FscpV2AccountPasswordStore.shared.peek(owner))
            // Usable UI: ready encryption, open thread, no banner, no secret in state.
            assertTrue(fscpEncryptionReady(controller.state.value))
            assertFalse(fscpThreadLocked(controller.state.value))
            assertNull(fscpThreadBlockedTextKey(controller.state.value))
            assertNull(fscpListBanner(controller.state.value))
            assertFalse(controller.state.value.toString().contains("correct-pass"))
            // History opened with the same password as its bounded fallback.
            awaitHistoryLookup(session, owner, historyWire)
            assertEquals(
                "from history",
                fscpPreviewText(session.lookup(owner, historyWire).toString()),
            )
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
            FscpV2OwnPlaintext.clear()
        }
    }

    @Test
    fun `changed login password opens keys and history with the sheet password in one pass`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        FscpV2OwnPlaintext.clear()
        try {
            val pending = fscpV2PendingBundleJson(owner, device, epoch)
            val active = fscpV2ActiveBundleJson(owner, device, epoch)
            val gateway = FakeGateway().apply {
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
                bundlesResult = FscpOutcome.Completed(bundlesDto(pending = pending, active = active))
                // The account password changed: the stored login password no longer opens the backup.
                restoreResult = FscpOutcome.Completed(
                    backupDto(FscpV2BackupOutcomeStatus.Rejected, code = FscpV2BackupOutcomeCode.Unreadable),
                )
            }
            val api = FakeFscpV2Api().apply {
                deviceListResult = FscpV2DeviceListRead.Ok(
                    epoch,
                    listOf(FscpV2DeviceRef(device, "device-key-id")),
                )
                deviceBundleResult = FscpV2DeviceBundleRead.Found("pending", pending)
                requireApproval = false
            }
            FscpV2AccountPasswordStore.shared.set(owner, "new-login-pass")
            // Key backup and history both still live under the previous password.
            val material = createHistoryBackupKeyMaterialV2(password = "old-pass", kdf = historyKdf)
            val historyWire = "fscp2:history-only"
            val stored = sealHistoryBackupRecordV2(
                plaintext = FscpHistoryBackupPlaintext(
                    version = 2,
                    userUuid = owner,
                    primaryKeyEpochId = epoch,
                    entries = listOf(
                        buildHistoryBackupEntryV2(
                            wire = historyWire,
                            plaintext = fscpTextPlaintextJson("from history", "2025-12-20T12:00:00.000Z"),
                            createdAt = "2025-12-20T12:00:00.000Z",
                        ),
                    ),
                ),
                key = fscpHistoryFromBase64Url(material.keyBase64Url),
                historyRevision = 1L,
                historyBackupKeyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
                createdAt = "2025-12-20T12:00:00.000Z",
                updatedAt = "2025-12-20T12:00:00.000Z",
                kdf = historyKdf,
                nonce = ByteArray(24) { 5 },
            )
            val transport = HistoryTransport()
            transport.responder = { method ->
                if (method == BridgeHttpMethod.GET) {
                    FscpV2HttpResponse(200, buildJsonObject { put("historyBackup", stored.toJson()) })
                } else {
                    FscpV2HttpResponse(204, null)
                }
            }
            val session = FscpV2HistoryBackupSession(
                transport = transport,
                getPassword = { FscpV2AccountPasswordStore.shared.peek(owner) },
                getDeviceUuid = { device },
                getPrimaryKeyEpochId = { epoch },
                scope = CoroutineScope(Dispatchers.Unconfined),
                now = { "2025-12-20T12:00:00.000Z" },
                nowMs = { 1L },
                flushDelayMs = 0L,
            )
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = FscpV2Provisioner(
                    commands = gateway,
                    api = api,
                    deviceUuidProvider = { device },
                    newUuid = fscpV2TestUuidSequence(),
                    nowIso = { "2026-12-26T12:00:00.000Z" },
                    historyBackup = session,
                ),
                historyBackup = session,
            )
            controller.refreshBootstrapState()
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            assertTrue(transport.requests.isEmpty())

            // The user supplies the previous password that actually opens the backup.
            gateway.restoreResult = FscpOutcome.Completed(
                backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
            )
            val unlock = controller.unlockWithPassword("old-pass")

            assertEquals(FscpUnlockUiState.Success, unlock)
            assertEquals(FscpProvisioningState.Active, controller.state.value.provisioning)
            assertEquals("old-pass", gateway.restoreRequests.last().password)
            // One history pass: the stored login password misses, the proved sheet one opens it.
            awaitHistoryLookup(session, owner, historyWire)
            assertEquals("from history", fscpPreviewText(session.lookup(owner, historyWire).toString()))
            assertEquals(1, transport.requests.count { it.first == BridgeHttpMethod.GET })
            // Restore-only: the proved sheet password never replaced the login password.
            assertEquals("new-login-pass", FscpV2AccountPasswordStore.shared.peek(owner))
            assertNull(fscpListBanner(controller.state.value))
            assertNull(fscpThreadBlockedTextKey(controller.state.value))
            assertFalse(controller.state.value.toString().contains("old-pass"))
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
            FscpV2OwnPlaintext.clear()
        }
    }

    @Test
    fun `manual unlock never creates a first epoch from the sheet password`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val gateway = FakeGateway().apply {
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
                bundlesResult = FscpOutcome.Completed(bundlesDto())
            }
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, FakeFscpV2Api()),
            )
            controller.refreshBootstrapState()
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)

            val insecure = controller.unlockWithPassword("sheet-pass")

            assertEquals(
                FscpUnlockUiState.Error("mobile.chat.unlock.failed", retryable = true),
                insecure,
            )
            // Bootstrap reads only the confirmed login provider: the sheet password creates nothing.
            assertTrue(gateway.bootstrapRequests.isEmpty())
            assertTrue(gateway.restoreRequests.isEmpty())
            assertNull(FscpV2AccountPasswordStore.shared.peek(owner))
            assertEquals(FscpProvisioningState.PasswordRequired, controller.state.value.provisioning)
            assertFalse(fscpEncryptionReady(controller.state.value))
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `unlock keeps the v1 path when no provisioner is wired`() = runBlocking {
        val gateway = FakeGateway()
        gateway.syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
        val controller = controller(gateway)

        assertEquals(FscpUnlockUiState.Success, controller.unlockWithPassword("pw"))
        assertEquals(1, gateway.syncRequests.size)
        assertTrue(gateway.restoreRequests.isEmpty())
    }

    @Test
    fun `unlock with a live provisioner never falls back to v1 sync or material wipe`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val gateway = FakeGateway().apply {
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.KeyMismatch))
                bundlesResult = FscpOutcome.Completed(bundlesDto())
                syncResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            }
            val api = FakeFscpV2Api().apply {
                // The epoch read fails: the v2 verdict stays unproven.
                deviceListResult = FscpV2DeviceListRead.Failed(503, "transport")
            }
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, api),
            )
            controller.refreshBootstrapState()
            assertEquals(FscpInitialCheck.FAILED, controller.state.value.initialCheck)

            val unlock = controller.unlockWithPassword("pw")

            assertEquals(FscpUnlockUiState.Error("mobile.chat.unlock.failed", retryable = true), unlock)
            // A live provisioner owns the password path: no v1 sync, no local material wipe.
            assertTrue(gateway.syncRequests.isEmpty())
            assertFalse(gateway.order.contains("clearMaterial"))
            assertTrue(gateway.restoreRequests.isEmpty())
            assertEquals(FscpInitialCheck.FAILED, controller.state.value.initialCheck)
            assertEquals(
                FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
                fscpListBanner(controller.state.value),
            )
            assertFalse(fscpEncryptionReady(controller.state.value))
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `epoch read failure over a legacy needs restore answers retry until v2 proves it`() = runBlocking {
        FscpV2AccountPasswordStore.shared.clearAll()
        try {
            val pending = fscpV2PendingBundleJson(owner, device, epoch)
            val active = fscpV2ActiveBundleJson(owner, device, epoch)
            val gateway = FakeGateway().apply {
                // v1 still says the device has no keys; the v2 answer must decide.
                resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
                bundlesResult = FscpOutcome.Completed(bundlesDto(pending = pending, active = active))
            }
            val api = FakeFscpV2Api().apply {
                deviceListResult = FscpV2DeviceListRead.Failed(503, "transport")
                deviceBundleResult = FscpV2DeviceBundleRead.Found("active", active)
            }
            val controller = FscpController.forTest(
                gateway = gateway,
                ownerProvider = { owner },
                provisioner = v2Provisioner(gateway, api),
            )

            controller.refreshBootstrapState()

            val failed = controller.state.value
            assertEquals(FscpInitialCheck.FAILED, failed.initialCheck)
            assertEquals(
                FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
                fscpListBanner(failed),
            )
            assertEquals("mobile.chat.unlock.network_error", fscpThreadBlockedTextKey(failed))
            // No premature v1 verdict: no keys prompt, no auto unlock, no ready, no v1 sync.
            assertFalse(fscpAutoOpenUnlock(failed))
            assertFalse(fscpEncryptionReady(failed))
            assertTrue(fscpThreadLocked(failed))
            assertTrue(gateway.syncRequests.isEmpty())

            // The retry proves the v2 verdict and settles the check.
            api.deviceListResult = FscpV2DeviceListRead.Ok(
                epoch,
                listOf(FscpV2DeviceRef(device, "device-key-id")),
            )
            assertEquals(FscpProvisioningState.AlreadyActive, controller.retryProvisioning())

            val settled = controller.state.value
            assertEquals(FscpInitialCheck.SETTLED, settled.initialCheck)
            assertTrue(fscpEncryptionReady(settled))
            assertNull(fscpListBanner(settled))
            assertNull(fscpThreadBlockedTextKey(settled))
            assertTrue(gateway.syncRequests.isEmpty())
        } finally {
            FscpV2AccountPasswordStore.shared.clearAll()
        }
    }

    @Test
    fun `receiveWire and preview answer own rows from the own plaintext cache`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val controller = controller(gateway)
        val ownWire = wireOf(
            buildJsonObject {
                put("senderUserUuid", owner)
                put("senderDeviceUuid", device)
            },
        )
        FscpV2OwnPlaintext.record(owner, "m-own", ownWire, "my message", "2025-12-20T12:00:00.000Z")
        val opened = controller.receiveWire(owner, ownWire, messageUuid = "m-own")
        assertTrue(opened is FscpReceiveUiOutcome.Opened)
        assertEquals("my message", (opened as FscpReceiveUiOutcome.Opened).text)
        assertEquals(owner, opened.senderUserUuid)
        assertTrue(gateway.receiveRequests.isEmpty())
        assertEquals(FscpPreviewUiState.Ready("my message"), controller.loadPreview(owner, ownWire))
        assertTrue(gateway.previewRequests.isEmpty())
        FscpV2OwnPlaintext.clear()
    }

    @Test
    fun `receiveWire falls back to history backup and captures opened plaintext`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val transport = HistoryTransport()
        val wire = factsWire()
        val storedEntry = buildHistoryBackupEntryV2(
            wire = wire,
            plaintext = fscpTextPlaintextJson("from history", "2025-12-20T12:00:00.000Z"),
            createdAt = "2025-12-20T12:00:00.000Z",
        )
        val stored = historyRecord(listOf(storedEntry))
        transport.responder = { method ->
            when (method) {
                BridgeHttpMethod.GET -> FscpV2HttpResponse(
                    200,
                    buildJsonObject { put("historyBackup", stored.toJson()) },
                )
                else -> FscpV2HttpResponse(204, null)
            }
        }
        val session = historySession(transport)
        val controller = controller(gateway, historyBackup = session)
        gateway.receiveResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "cannot open")
        val fallback = controller.receiveWire(owner, wire)
        assertTrue(fallback is FscpReceiveUiOutcome.Opened)
        assertEquals("from history", (fallback as FscpReceiveUiOutcome.Opened).text)

        val freshWire = wireOf(
            buildJsonObject {
                put("senderUserUuid", peer)
                put("senderDeviceUuid", "00000000-0000-4000-8000-000000000593")
            },
        )
        gateway.receiveResult = FscpOutcome.Completed(
            receivedDto(
                FscpV2ReceiveOutcome.Opened,
                fscpTextPlaintextJson("fresh", "2025-12-20T12:01:00.000Z").toString(),
            ),
        )
        val fresh = controller.receiveWire(owner, freshWire)
        assertEquals("fresh", (fresh as FscpReceiveUiOutcome.Opened).text)
        assertNotNull(session.lookup(owner, freshWire))
        session.flush(owner)
        val post = transport.requests.last { it.first == BridgeHttpMethod.POST }
        val uploaded = parseHistoryBackupRecordV2(post.third)
        assertEquals(2L, uploaded.historyRevision)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, historyMaterial)
        assertEquals(2, opened.plaintext.entries.size)
        assertTrue(opened.plaintext.entries.any { it.wireHashBase64Url == storedEntry.wireHashBase64Url })
    }

    @Test
    fun `receiveWire history fallback returns image blocks`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val transport = HistoryTransport()
        val wire = factsWire()
        val storedEntry = buildHistoryBackupEntryV2(
            wire = wire,
            plaintext = imagePlaintext(),
            createdAt = "2025-12-20T12:00:00.000Z",
        )
        val stored = historyRecord(listOf(storedEntry))
        transport.responder = { method ->
            if (method == BridgeHttpMethod.GET) {
                FscpV2HttpResponse(200, buildJsonObject { put("historyBackup", stored.toJson()) })
            } else {
                FscpV2HttpResponse(204, null)
            }
        }
        val controller = controller(gateway, historyBackup = historySession(transport))
        gateway.receiveResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "cannot open")
        val fallback = controller.receiveWire(owner, wire)
        assertTrue(fallback is FscpReceiveUiOutcome.Opened)
        fallback as FscpReceiveUiOutcome.Opened
        assertNull(fallback.text)
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", fallback.images.single().assetUuid)
    }

    @Test
    fun `receiveWire opens a legacy fscp1 wire from the account history backup`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val transport = HistoryTransport()
        val wire = "fscp1:legacy-history"
        val storedEntry = buildHistoryBackupEntryV2(
            wire = wire,
            plaintext = fscpTextPlaintextJson("legacy from web", "2025-11-09T12:00:00.000Z"),
            createdAt = "2025-11-09T12:00:00.000Z",
        )
        val stored = historyRecord(listOf(storedEntry))
        transport.responder = { method ->
            if (method == BridgeHttpMethod.GET) {
                FscpV2HttpResponse(200, buildJsonObject { put("historyBackup", stored.toJson()) })
            } else {
                FscpV2HttpResponse(204, null)
            }
        }
        val controller = controller(gateway, historyBackup = historySession(transport))

        val opened = controller.receiveWire(owner, wire)
        assertTrue(opened is FscpReceiveUiOutcome.Opened)
        assertEquals("legacy from web", (opened as FscpReceiveUiOutcome.Opened).text)
        assertTrue(gateway.receiveRequests.isEmpty())

        assertEquals(
            FscpReceiveUiOutcome.Unreadable,
            controller.receiveWire(owner, "fscp1:not-in-history"),
        )
        assertEquals(
            FscpReceiveUiOutcome.Unreadable,
            controller.receiveWire(owner, "fscp1:not-in-history"),
        )
        assertEquals(1, transport.requests.size)
    }

    @Test
    fun `loadPreview resolves a legacy fscp1 row from history and marks a miss unavailable`() = runBlocking {
        val transport = HistoryTransport()
        val wire = "fscp1:legacy-preview"
        val storedEntry = buildHistoryBackupEntryV2(
            wire = wire,
            plaintext = fscpTextPlaintextJson("old preview", "2025-11-09T12:00:00.000Z"),
            createdAt = "2025-11-09T12:00:00.000Z",
        )
        val stored = historyRecord(listOf(storedEntry))
        transport.responder = { method ->
            if (method == BridgeHttpMethod.GET) {
                FscpV2HttpResponse(200, buildJsonObject { put("historyBackup", stored.toJson()) })
            } else {
                FscpV2HttpResponse(204, null)
            }
        }
        val controller = controller(FakeGateway(), historyBackup = historySession(transport))

        assertEquals(FscpPreviewUiState.Ready("old preview"), controller.loadPreview(owner, wire))
        assertEquals(
            FscpPreviewUiState.Unavailable,
            controller.loadPreview(owner, "fscp1:not-in-history"),
        )
        assertEquals(
            FscpPreviewUiState.Unavailable,
            controller.loadPreview(owner, "fscp1:not-in-history"),
        )
        assertEquals(
            FscpPreviewUiState.Passthrough,
            controller.loadPreview(owner, "plain body"),
        )
    }

    @Test
    fun `legacy fscp1 miss without history is cached as terminal and never looked up again`() = runBlocking {
        val gateway = FakeGateway()
        val transport = HistoryTransport()
        val cache = FscpMessageCache()
        var nowMs = 1L
        val session = FscpV2HistoryBackupSession(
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
            now = { "2025-12-20T12:00:00.000Z" },
            nowMs = { nowMs },
            flushDelayMs = 0L,
        )
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            historyBackup = session,
            messageCache = cache,
        )
        val wire = "fscp1:missing-everywhere"

        assertEquals(FscpPreviewUiState.Unavailable, controller.loadPreview(owner, wire))
        assertTrue(cache.isUnreadable(owner, wire))
        assertEquals(FscpPreviewUiState.Unavailable, cache.getPreview(owner, wire))
        assertEquals(FscpReceiveUiOutcome.Unreadable, controller.receiveWire(owner, wire))
        val requestsAfterFirstPass = transport.requests.size
        assertEquals(1, requestsAfterFirstPass)

        nowMs += 60_000L
        assertEquals(FscpPreviewUiState.Unavailable, controller.loadPreview(owner, wire))
        assertEquals(FscpReceiveUiOutcome.Unreadable, controller.receiveWire(owner, wire))
        assertEquals(requestsAfterFirstPass, transport.requests.size)
        assertTrue(gateway.receiveRequests.isEmpty())
    }

    @Test
    fun `legacy fscp1 unreadable verdict survives a process restart without history lookups`() = runBlocking {
        val gateway = FakeGateway()
        val transport = HistoryTransport()
        val store = object : FscpLegacyUnreadableStore {
            private val byOwner = mutableMapOf<String, MutableSet<String>>()
            override fun contains(ownerUserUuid: String, wireHash: String): Boolean =
                byOwner[ownerUserUuid]?.contains(wireHash) == true

            override fun add(ownerUserUuid: String, wireHash: String) {
                byOwner.getOrPut(ownerUserUuid) { mutableSetOf() }.add(wireHash)
            }

            override fun clear(ownerUserUuid: String?) {
                if (ownerUserUuid == null) byOwner.clear() else byOwner.remove(ownerUserUuid)
            }
        }
        val wire = "fscp1:unreadable-after-restart"
        val firstCache = FscpMessageCache(unreadableStore = store)
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            historyBackup = historySession(transport),
            messageCache = firstCache,
        )
        assertEquals(FscpPreviewUiState.Unavailable, first.loadPreview(owner, wire))
        assertTrue(firstCache.isUnreadable(owner, wire))
        assertEquals(1, transport.requests.size)

        transport.requests.clear()
        val restartedCache = FscpMessageCache(unreadableStore = store)
        val restarted = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            historyBackup = historySession(transport),
            messageCache = restartedCache,
        )
        assertEquals(
            FscpPreviewUiState.Unavailable,
            restartedCache.getTerminalPreview(owner, wire),
        )
        assertEquals(FscpPreviewUiState.Unavailable, restarted.loadPreview(owner, wire))
        assertEquals(FscpReceiveUiOutcome.Unreadable, restarted.receiveWire(owner, wire))
        assertTrue(transport.requests.isEmpty())
        assertTrue(gateway.receiveRequests.isEmpty())
    }

    @Test
    fun `sendDm records own plaintext and captures history on upload ack`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val wire = "fscp2:own-sent"
        gateway.sendResult = FscpOutcome.Completed(
            FscpV2SentDto(requestId = 1L, messageUuid = "m1", wire = wire),
        )
        gateway.retryResults.add(
            FscpOutcome.Completed(
                FscpV2SendRetryDto(
                    requestId = 1L,
                    action = FscpV2SendRetryAction.ClearStored,
                    code = null,
                    messageUuid = "m1",
                    newMessageUuid = null,
                    wire = null,
                ),
            ),
        )
        val transport = HistoryTransport()
        transport.responder = { method ->
            if (method == BridgeHttpMethod.GET) FscpV2HttpResponse(404, null) else FscpV2HttpResponse(204, null)
        }
        val session = historySession(transport)
        val controller = controller(gateway, historyBackup = session)
        val request = sendDmRequest().copy(
            plaintext = fscpTextPlaintextJson("hello", "2025-12-20T12:00:00.000Z"),
            createdAt = "2025-12-20T12:00:00.000Z",
        )
        val state = controller.sendDm(
            request = request,
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m2",
        )
        assertEquals(FscpSendUiState.Sent("m1"), state)
        val own = FscpV2OwnPlaintext.read(owner, wire = wire)
        assertNotNull(own)
        assertEquals("hello", own!!.text)
        session.flush(owner)
        val post = transport.requests.last { it.first == BridgeHttpMethod.POST }
        val uploaded = parseHistoryBackupRecordV2(post.third)
        assertEquals(1L, uploaded.historyRevision)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, historyMaterial)
        assertEquals(historyWireHashV2(wire), opened.plaintext.entries.single().wireHashBase64Url)
        FscpV2OwnPlaintext.clear()
    }

    @Test
    fun `sendDm records own image plaintext and answers own rows locally`() = runBlocking {
        FscpV2OwnPlaintext.clear()
        val gateway = FakeGateway()
        val wire = wireOf(
            buildJsonObject {
                put("senderUserUuid", owner)
                put("senderDeviceUuid", device)
            },
        )
        gateway.sendResult = FscpOutcome.Completed(
            FscpV2SentDto(requestId = 1L, messageUuid = "m-img", wire = wire),
        )
        gateway.retryResults.add(
            FscpOutcome.Completed(
                FscpV2SendRetryDto(
                    requestId = 1L,
                    action = FscpV2SendRetryAction.ClearStored,
                    code = null,
                    messageUuid = "m-img",
                    newMessageUuid = null,
                    wire = null,
                ),
            ),
        )
        val transport = HistoryTransport()
        transport.responder = { method ->
            if (method == BridgeHttpMethod.GET) FscpV2HttpResponse(404, null) else FscpV2HttpResponse(204, null)
        }
        val session = historySession(transport)
        val controller = controller(gateway, historyBackup = session)
        val request = sendDmRequest("m-img").copy(
            plaintext = imagePlaintext(),
            createdAt = "2025-12-20T12:00:00.000Z",
        )
        val state = controller.sendDm(
            request = request,
            uploadWire = { FscpSendAttemptOutcome.ACKED },
            regeneratedMessageUuid = "m-next",
        )
        assertEquals(FscpSendUiState.Sent("m-img"), state)
        val own = FscpV2OwnPlaintext.read(owner, wire = wire)
        assertNotNull(own)
        assertNull(own!!.text)
        assertEquals("image/x-flora-frc-i", own.images.single().contentType)

        assertEquals(FscpPreviewUiState.Media, controller.loadPreview(owner, wire))
        val opened = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened
        assertNull(opened.text)
        assertEquals("image/x-flora-frc-i", opened.images.single().contentType)
        assertTrue(gateway.receiveRequests.isEmpty())

        session.flush(owner)
        val post = transport.requests.last { it.first == BridgeHttpMethod.POST }
        val uploaded = parseHistoryBackupRecordV2(post.third)
        val history = openHistoryBackupRecordWithKeyV2(owner, uploaded, historyMaterial)
        val saved = history.plaintext.entries.single().plaintext
        val savedBlock = (saved["blocks"] as JsonArray).single() as JsonObject
        assertEquals("image", (savedBlock["kind"] as JsonPrimitive).content)
        FscpV2OwnPlaintext.clear()
    }

    @Test
    fun `second controller reuses settled bootstrap verdict within ttl`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(activeBundles())
        }
        val api = activeDeviceApi()
        val provisioner = explicitProvisioner(gateway, api)
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, first.refreshBootstrapState())
        val settled = first.state.value
        assertEquals(FscpInitialCheck.SETTLED, settled.initialCheck)
        assertEquals(FscpProvisioningState.AlreadyActive, settled.provisioning)
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(1, gateway.bundlesRequests.size)
        val apiCalls = api.calls.toList()
        assertNotNull(cache.get(owner))

        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, second.refreshBootstrapState())
        val cached = second.state.value
        assertEquals(FscpInitialCheck.SETTLED, cached.initialCheck)
        assertEquals(settled.status, cached.status)
        assertEquals(settled.provisioning, cached.provisioning)
        assertEquals(settled.backup, cached.backup)
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(1, gateway.bundlesRequests.size)
        assertEquals(apiCalls, api.calls)
    }

    @Test
    fun `expired bootstrap verdict forces a full pass`() = runBlocking {
        var clock = 1_000L
        val cache = FscpBootstrapCache(clock = { clock })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(activeBundles())
        }
        val api = activeDeviceApi()
        val provisioner = explicitProvisioner(gateway, api)
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        first.refreshBootstrapState()
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(1, gateway.bundlesRequests.size)

        clock += FSCP_BOOTSTRAP_CACHE_TTL_MS
        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, second.refreshBootstrapState())
        assertEquals(FscpProvisioningState.AlreadyActive, second.state.value.provisioning)
        assertEquals(2, gateway.resolveRequests.size)
        assertEquals(2, gateway.bundlesRequests.size)
        assertEquals(4, api.calls.size)
        assertNotNull(cache.get(owner))
    }

    @Test
    fun `cleared bootstrap cache is a miss`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(activeBundles())
        }
        val provisioner = explicitProvisioner(gateway, activeDeviceApi())
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        first.refreshBootstrapState()
        assertEquals(1, gateway.resolveRequests.size)

        cache.clear()
        assertNull(cache.get(owner))

        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        second.refreshBootstrapState()
        assertEquals(2, gateway.resolveRequests.size)
        assertEquals(2, gateway.bundlesRequests.size)
    }

    @Test
    fun `transient and failed bootstrap verdicts are not cached`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val failing = FakeGateway().apply {
            resolveResult = FscpOutcome.Rejected(FfiAbi.HOST_ERROR, "host")
        }
        val first = FscpController.forTest(
            gateway = failing,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.TRANSIENT_ERROR, first.refreshBootstrapState())
        assertEquals(FscpInitialCheck.FAILED, first.state.value.initialCheck)
        assertNull(cache.get(owner))
        val second = FscpController.forTest(
            gateway = failing,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        second.refreshBootstrapState()
        assertEquals(2, failing.resolveRequests.size)

        // A raw provisioning failure is not cached even when v1 says READY.
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(activeBundles())
        }
        val api = FakeFscpV2Api().apply {
            deviceListResult = FscpV2DeviceListRead.Failed(503, "transport")
        }
        val provisioner = explicitProvisioner(gateway, api)
        val failed = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        failed.refreshBootstrapState()
        assertEquals(FscpProvisioningState.Unavailable, failed.state.value.provisioning)
        assertNull(cache.get(owner))
        val retry = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        retry.refreshBootstrapState()
        assertEquals(2, gateway.resolveRequests.size)
    }

    @Test
    fun `missing owner verdict is not cached`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val gateway = FakeGateway()
        var ownerCalls = 0
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = {
                ownerCalls += 1
                null
            },
            bootstrapCache = cache,
        )
        first.refreshBootstrapState()
        assertEquals(FscpInitialCheck.NO_USER, first.state.value.initialCheck)
        assertEquals(3, ownerCalls)
        assertNull(cache.get(owner))
        assertTrue(gateway.resolveRequests.isEmpty())

        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = {
                ownerCalls += 1
                null
            },
            bootstrapCache = cache,
        )
        second.refreshBootstrapState()
        assertEquals(6, ownerCalls)
        assertTrue(gateway.resolveRequests.isEmpty())
    }

    @Test
    fun `retryProvisioning bypasses fresh cache and replaces its verdict`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(
                bundlesDto(active = fscpV2ActiveBundleJson(owner, device, epoch)),
            )
        }
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        first.refreshBootstrapState()
        assertEquals(FscpProvisioningState.Active, first.state.value.provisioning)
        assertEquals(1, gateway.resolveRequests.size)

        gateway.resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.NeedsRestore))
        gateway.bundlesResult = FscpOutcome.Completed(
            bundlesDto(pending = buildJsonObject { put("deviceUuid", device) }),
        )
        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(FscpProvisioningState.Pending, second.retryProvisioning())
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, second.state.value.status)
        assertEquals(2, gateway.resolveRequests.size)
        assertEquals(2, gateway.bundlesRequests.size)

        val cached = cache.get(owner)
        assertNotNull(cached)
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, cached!!.status)
        assertEquals(FscpProvisioningState.Pending, cached.provisioning)
        val third = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, third.refreshBootstrapState())
        assertEquals(FscpProvisioningState.Pending, third.state.value.provisioning)
        assertEquals(2, gateway.resolveRequests.size)
        assertEquals(2, gateway.bundlesRequests.size)
    }

    @Test
    fun `restore and rotate backup actions reset or refresh the cached verdict`() = runBlocking {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(
                bundlesDto(active = fscpV2ActiveBundleJson(owner, device, epoch)),
            )
            restoreResult = FscpOutcome.Completed(
                backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
            )
            rotateResult = FscpOutcome.Completed(
                backupDto(FscpV2BackupOutcomeStatus.Rotated, backupRevision = 3L),
            )
        }
        val populate = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        populate.refreshBootstrapState()
        assertNotNull(cache.get(owner))
        val resolveCalls = gateway.resolveRequests.size

        val restoreController = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(
            FscpBackupUiState.Restored(2L),
            restoreController.restoreKeyBackup(owner, epoch, "backup-pass"),
        )
        assertEquals(1, gateway.restoreRequests.size)
        val refreshed = cache.get(owner)
        assertNotNull(refreshed)
        assertEquals(FscpBootstrapStatus.READY, refreshed!!.status)
        assertEquals(FscpBackupUiState.Restored(2L), refreshed.backup)
        val afterRestore = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, afterRestore.refreshBootstrapState())
        assertEquals(FscpBootstrapStatus.READY, afterRestore.state.value.status)
        assertEquals(FscpBackupUiState.Restored(2L), afterRestore.state.value.backup)
        assertEquals(resolveCalls, gateway.resolveRequests.size)

        val rotateController = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        assertEquals(
            FscpBackupUiState.Rotated(3L),
            rotateController.rotateKeyBackupPassphrase(
                ownerUserUuid = owner,
                oldPassword = "old-pass",
                newPassword = "new-pass",
                updatedAt = "2026-12-26T12:00:00.000Z",
            ),
        )
        assertEquals(1, gateway.rotateRequests.size)
        assertNull(cache.get(owner))
        val afterRotate = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            bootstrapCache = cache,
        )
        afterRotate.refreshBootstrapState()
        assertEquals(resolveCalls + 1, gateway.resolveRequests.size)
    }

    @Test
    fun `process provisioner marker prevents restore across expired cache verdict`() = runBlocking {
        var clock = 1_000L
        val cache = FscpBootstrapCache(clock = { clock })
        val gateway = FakeGateway().apply {
            resolveResult = FscpOutcome.Completed(bootstrapEvent(BridgeFscpBootstrapStatus.Ready))
            bundlesResult = FscpOutcome.Completed(activeBundles())
            restoreResult = FscpOutcome.Completed(
                backupDto(FscpV2BackupOutcomeStatus.Restored, epochsApplied = 2L),
            )
        }
        val api = activeDeviceApi()
        val provisioner = explicitProvisioner(gateway, api, password = "pw")
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, first.refreshBootstrapState())
        assertEquals(FscpProvisioningState.AlreadyActive, first.state.value.provisioning)
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(1, gateway.bundlesRequests.size)
        assertEquals(1, gateway.restoreRequests.size)

        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        second.refreshBootstrapState()
        assertEquals(1, gateway.resolveRequests.size)
        assertEquals(1, gateway.bundlesRequests.size)
        assertEquals(1, gateway.restoreRequests.size)

        // TTL expiry re-runs provisioning on the same process instance; the marker skips restore.
        clock += FSCP_BOOTSTRAP_CACHE_TTL_MS
        val third = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        assertEquals(FscpBootstrapStatus.READY, third.refreshBootstrapState())
        assertEquals(2, gateway.resolveRequests.size)
        assertEquals(2, gateway.bundlesRequests.size)
        assertEquals(1, gateway.restoreRequests.size)

        // Wipe drops the marker: the next full pass restores again.
        provisioner.resetRestoredKeyBackupOwners()
        clock += FSCP_BOOTSTRAP_CACHE_TTL_MS
        val fourth = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            provisioner = provisioner,
            bootstrapCache = cache,
        )
        fourth.refreshBootstrapState()
        assertEquals(3, gateway.resolveRequests.size)
        assertEquals(2, gateway.restoreRequests.size)
    }

    private companion object {
        val DEFAULT_FIXTURE_SCENARIO = FscpFixtureScenario.DEFAULT
    }
}
