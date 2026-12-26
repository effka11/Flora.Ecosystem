package social.flora.ffi

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeFscpBootstrapStatus
import social.flora.ffi.contracts.BridgeFscpEpochStatus
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.FscpBootstrapEventDto
import social.flora.ffi.contracts.FscpBootstrapResultDto
import social.flora.ffi.contracts.FscpCheckEpochRequest
import social.flora.ffi.contracts.FscpEpochEventDto
import social.flora.ffi.contracts.FscpMaterialEventDto
import social.flora.ffi.contracts.FscpMaterialRequest
import social.flora.ffi.contracts.FscpResolveRequest
import social.flora.ffi.contracts.FscpSyncOnLoginRequest
import social.flora.ffi.contracts.FscpV2ApplyD2dEnvelopeRequest
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapEpochRequest
import social.flora.ffi.contracts.FscpV2BootstrapEpochWithPasswordRequest
import social.flora.ffi.contracts.FscpV2BootstrapFlowState
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2D2dEnvelopeBuiltDto
import social.flora.ffi.contracts.FscpV2D2dTargetPreparedDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceApproverStatus
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2DeviceProofDto
import social.flora.ffi.contracts.FscpV2DeviceRefDto
import social.flora.ffi.contracts.FscpV2EstablishInboundRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2HandshakeDto
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2PrepareD2dTargetRequest
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest
import social.flora.ffi.contracts.FscpV2RotateKeyBackupPassphraseRequest
import social.flora.ffi.contracts.FscpV2SafetyIdentityDto
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendAttemptOutcome
import social.flora.ffi.contracts.FscpV2SendD2dRecoveryRequest
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRecipientDto
import social.flora.ffi.contracts.FscpV2SendRetryAction
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SenderDeviceStatus
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SessionDto
import social.flora.ffi.contracts.FscpV2SignDeviceApprovalRequest
import social.flora.ffi.contracts.FscpV2SignDeviceProofRequest
import social.flora.ffi.contracts.FscpV2StoredDeviceStatus

class FscpCommandsTest {
    private data class CommandCall(
        val kind: Int,
        val requestId: Long,
        val payload: ByteArray?,
    )

    private class FakeTransport : FfiTransport {
        var availableValue = true
        var onCommand: (Int, Long, ByteArray?) -> Int = { _, _, _ -> FfiAbi.OK }
        val commands = ArrayList<CommandCall>()
        val cancelledIds = ArrayList<Long>()
        private val pending = ArrayDeque<ByteArray>()

        override fun available(): Boolean = availableValue

        override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

        override fun subscribe(mask: Int): Long = 77L

        override fun unsubscribe(id: Long): Int = FfiAbi.OK

        override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
            synchronized(pending) {
                val bytes = pending.removeFirstOrNull()
                if (bytes == null) {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = 0L
                    null
                } else {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = bytes.size.toLong()
                    bytes
                }
            }

        override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int {
            synchronized(pending) {
                commands.add(CommandCall(kind, requestId, payload))
            }
            return onCommand(kind, requestId, payload)
        }

        override fun cancel(requestId: Long): Int {
            cancelledIds.add(requestId)
            return FfiAbi.OK
        }

        override fun configureStateStore(path: String): Int = FfiAbi.OK

        fun enqueueFrames(vararg frames: ByteArray) {
            val combined = encodeFrames(*frames)
            synchronized(pending) {
                pending.addLast(combined)
            }
        }

        fun wake() {
            FloraClientFfiNative.wakeHandler?.invoke()
        }
    }

    private fun completedJson(
        requestId: Long,
        status: BridgeCommandStatus = BridgeCommandStatus.Ok,
        errorCode: Int? = null,
        error: String? = null,
    ): String = Json.encodeToString(
        CommandResultDto.serializer(),
        CommandResultDto(requestId = requestId, status = status, errorCode = errorCode, error = error),
    )

    private fun encodeEvent(kind: Int, payload: String): ByteArray = encodeFrame(kind, payload)

    private fun <T> runSubscribed(
        transport: FakeTransport,
        block: suspend (FfiClient) -> T,
    ): T {
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            return runBlocking { block(client) }
        } finally {
            client.unsubscribe()
        }
    }

    private val handshake = FscpV2HandshakeDto(
        recipientDeviceKeyId = "recipient-key",
        recipientSignedPreKeyId = "signed-prekey",
        recipientOneTimePreKeyId = null,
        ephemeralPublicKeyBase64Url = "ephemeral",
        mlKemCiphertextBase64Url = "ciphertext",
    )

    private val identity = FscpV2SafetyIdentityDto(
        ed25519PublicKeyBase64Url = "ed-key",
        keyEpochId = "epoch-1",
        mlDsa65PublicKeyBase64Url = "mldsa-key",
        userUuid = "user-1",
    )

    private fun bundle(tag: String): JsonObject = JsonObject(
        mapOf("deviceUuid" to JsonPrimitive("device-$tag")),
    )

    private fun sendDmRequest(): FscpV2SendDmRequest = FscpV2SendDmRequest(
        ownerUserUuid = "owner-1",
        conversationUuid = "conversation-1",
        keyEpochId = "epoch-1",
        messageUuid = "message-1",
        messageKeyId = "message-key-1",
        senderUserUuid = "owner-1",
        senderDeviceUuid = "device-1",
        createdAt = "2025-01-01T00:00:00.000Z",
        plaintext = JsonObject(
            mapOf(
                "type" to JsonPrimitive("blocks"),
                "version" to JsonPrimitive(1),
                "blocks" to JsonArray(
                    listOf(
                        JsonObject(
                            mapOf(
                                "kind" to JsonPrimitive("text"),
                                "body" to JsonPrimitive("hello"),
                            ),
                        ),
                    ),
                ),
                "clientCreatedAt" to JsonPrimitive("2025-01-01T00:00:00.000Z"),
            ),
        ),
        recipients = listOf(
            FscpV2SendRecipientDto(
                userUuid = "peer-1",
                deviceUuid = "peer-device-1",
                recipientDeviceKeyId = "peer-key",
                sessionId = "session-1",
                handshake = handshake,
            ),
        ),
        senderDeviceKeyBundle = bundle("sender"),
        frankTagBase64Url = null,
        senderDevices = listOf(
            FscpV2DeviceRefDto(userUuid = "owner-1", deviceUuid = "device-1", deviceKeyId = "key-1"),
        ),
        receiverDevices = listOf(
            FscpV2DeviceRefDto(userUuid = "peer-1", deviceUuid = "peer-device-1", deviceKeyId = "peer-key"),
        ),
        senderOtherEpochDevices = emptyList(),
    )

    private fun receiveDmRequest(): FscpV2ReceiveDmRequest = FscpV2ReceiveDmRequest(
        ownerUserUuid = "owner-1",
        wire = "fscp2:d2lyZQ",
        senderUserUuid = "peer-1",
        senderDeviceUuid = "peer-device-1",
        senderDeviceStatus = FscpV2SenderDeviceStatus.Active,
        senderEpochCurrent = true,
        senderBundleRevisionRetained = true,
        receivedAtUnixSeconds = 1_700_000_000L,
    )

    private fun bootstrapEpochRequest(): FscpV2BootstrapEpochRequest = FscpV2BootstrapEpochRequest(
        backupKeyId = "backup-1",
        createdAt = "2025-01-01T00:00:00.000Z",
        deviceUuid = "device-1",
        idempotencyKey = "idempotency-1",
        newKeyEpochId = "epoch-1",
        oneTimePreKeyIds = listOf("opk-1", "opk-2"),
        ownerUserUuid = "owner-1",
        signedPreKeyId = "spk-1",
        updatedAt = "2025-01-01T00:00:00.000Z",
        uxConfirmationId = "confirm-1",
    )

    private val cases: List<FscpCase> = listOf(
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_RESOLVE,
            eventKind = FfiAbi.EVENT_FSCP_BOOTSTRAP,
            serializer = FscpResolveRequest.serializer(),
            request = FscpResolveRequest(
                ownerUserUuid = "owner-1",
                accountPassword = "secret",
                preferBackupOverLocal = true,
                forceRestoreFromBackupOnLogin = false,
            ),
            event = { id -> FscpBootstrapEventDto(id, bootstrapResult(), null, null, null) },
            call = { client, id ->
                client.fscpResolve(
                    FscpResolveRequest("owner-1", "secret", true, false),
                    requestId = id,
                )
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_SYNC_ON_LOGIN,
            eventKind = FfiAbi.EVENT_FSCP_BOOTSTRAP,
            serializer = FscpSyncOnLoginRequest.serializer(),
            request = FscpSyncOnLoginRequest(
                ownerUserUuid = "owner-1",
                accountPassword = "secret",
                autoPublishOnMismatch = false,
                preferBackupOverLocal = true,
                forceRestoreFromBackupOnLogin = true,
                skipKeyBackupUpload = true,
                authoritativeOverwrite = false,
            ),
            event = { id -> FscpBootstrapEventDto(id, bootstrapResult(), false, null, 1L) },
            call = { client, id ->
                client.fscpSyncOnLogin(
                    FscpSyncOnLoginRequest("owner-1", "secret", false, true, true, true, false),
                    requestId = id,
                )
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_CHECK_EPOCH,
            eventKind = FfiAbi.EVENT_FSCP_EPOCH,
            serializer = FscpCheckEpochRequest.serializer(),
            request = FscpCheckEpochRequest(lastEpoch = 2L, lastSequence = 5L),
            event = { id -> FscpEpochEventDto(id, BridgeFscpEpochStatus.Accepted, 3L, 7L) },
            call = { client, id -> client.fscpCheckEpoch(FscpCheckEpochRequest(2L, 5L), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_MATERIAL_STATUS,
            eventKind = FfiAbi.EVENT_FSCP_MATERIAL,
            serializer = FscpMaterialRequest.serializer(),
            request = FscpMaterialRequest("owner-1"),
            event = { id -> FscpMaterialEventDto(id, "owner-1", true, null, true) },
            call = { client, id ->
                client.fscpMaterialStatus(FscpMaterialRequest("owner-1"), requestId = id)
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_MATERIAL_ENSURE,
            eventKind = FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE,
            serializer = FscpV2MaterialEnsureRequest.serializer(),
            request = FscpV2MaterialEnsureRequest(
                ownerUserUuid = "owner-1",
                deviceUuid = "device-1",
                keyEpochId = "epoch-1",
                signedPreKeyId = "spk-1",
                oneTimePreKeyIds = listOf("opk-1", "opk-2"),
            ),
            event = { id ->
                FscpV2MaterialStateDto(id, "owner-1", "device-1", "epoch-1", "key-1", true)
            },
            call = { client, id ->
                client.fscpV2MaterialEnsure(
                    FscpV2MaterialEnsureRequest("owner-1", "device-1", "epoch-1", "spk-1", listOf("opk-1", "opk-2")),
                    requestId = id,
                )
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_ESTABLISH_OUTBOUND,
            eventKind = FfiAbi.EVENT_FSCP_V2_SESSION,
            serializer = FscpV2EstablishOutboundRequest.serializer(),
            request = FscpV2EstablishOutboundRequest("owner-1", "{\"bundle\":true}", null),
            event = { id -> FscpV2SessionDto(id, "session-1", handshake) },
            call = { client, id ->
                client.fscpV2EstablishOutbound(
                    FscpV2EstablishOutboundRequest("owner-1", "{\"bundle\":true}", null),
                    requestId = id,
                )
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_ESTABLISH_INBOUND,
            eventKind = FfiAbi.EVENT_FSCP_V2_SESSION,
            serializer = FscpV2EstablishInboundRequest.serializer(),
            request = establishInboundRequest(),
            event = { id -> FscpV2SessionDto(id, "session-1", null) },
            call = { client, id ->
                client.fscpV2EstablishInbound(establishInboundRequest(), requestId = id)
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SEND_DM,
            eventKind = FfiAbi.EVENT_FSCP_V2_SENT,
            serializer = FscpV2SendDmRequest.serializer(),
            request = sendDmRequest(),
            event = { id -> FscpV2SentDto(id, "message-1", "fscp2:wire") },
            call = { client, id -> client.fscpV2SendDm(sendDmRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM,
            eventKind = FfiAbi.EVENT_FSCP_V2_RECEIVED,
            serializer = FscpV2ReceiveDmRequest.serializer(),
            request = receiveDmRequest(),
            event = { id -> FscpV2ReceivedDto(id, FscpV2ReceiveOutcome.Opened, "{}", null, null, null) },
            call = { client, id -> client.fscpV2ReceiveDm(receiveDmRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_DEVICE_BUNDLES,
            eventKind = FfiAbi.EVENT_FSCP_V2_BUNDLES,
            serializer = FscpV2DeviceBundlesRequest.serializer(),
            request = FscpV2DeviceBundlesRequest("owner-1"),
            event = { id -> FscpV2DeviceBundlesDto(id, bundle("pending"), bundle("active")) },
            call = { client, id ->
                client.fscpV2DeviceBundles(FscpV2DeviceBundlesRequest("owner-1"), requestId = id)
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SAFETY_NUMBER,
            eventKind = FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER,
            serializer = FscpV2SafetyNumberRequest.serializer(),
            request = safetyNumberRequest(),
            event = { id -> FscpV2SafetyNumberDto(id, "a".repeat(128)) },
            call = { client, id -> client.fscpV2SafetyNumber(safetyNumberRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SEND_RETRY,
            eventKind = FfiAbi.EVENT_FSCP_V2_SEND_RETRY,
            serializer = FscpV2SendRetryRequest.serializer(),
            request = sendRetryRequest(),
            event = { id ->
                FscpV2SendRetryDto(id, FscpV2SendRetryAction.RetryPersistedWire, null, "message-1", null, "fscp2:wire")
            },
            call = { client, id -> client.fscpV2SendRetry(sendRetryRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL,
            eventKind = FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL,
            serializer = FscpV2SignDeviceApprovalRequest.serializer(),
            request = signDeviceApprovalRequest(),
            event = { id -> FscpV2DeviceApprovalDto("approval-mldsa", "approval-ed", "approver-1", id) },
            call = { client, id -> client.fscpV2SignDeviceApproval(signDeviceApprovalRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW,
            eventKind = FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW,
            serializer = FscpV2ReceiveDmRequest.serializer(),
            request = receiveDmRequest(),
            event = { id ->
                FscpV2ReceivedDto(id, FscpV2ReceiveOutcome.Opened, "{\"text\":\"hi\"}", null, null, null)
            },
            call = { client, id -> client.fscpV2ReceiveDmPreview(receiveDmRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE,
            eventKind = FfiAbi.EVENT_FSCP_V2_D2D_APPLIED,
            serializer = FscpV2ApplyD2dEnvelopeRequest.serializer(),
            request = applyD2dEnvelopeRequest(),
            event = { id -> FscpV2D2dAppliedDto(2L, "recovery-1", id) },
            call = { client, id -> client.fscpV2ApplyD2dEnvelope(applyD2dEnvelopeRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH,
            eventKind = FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME,
            serializer = FscpV2BootstrapEpochRequest.serializer(),
            request = bootstrapEpochRequest(),
            event = { id -> bootstrappedOutcome(id) },
            call = { client, id -> client.fscpV2BootstrapEpoch(bootstrapEpochRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_PREPARE_D2D_TARGET,
            eventKind = FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED,
            serializer = FscpV2PrepareD2dTargetRequest.serializer(),
            request = prepareD2dTargetRequest(),
            event = { id -> FscpV2D2dTargetPreparedDto("target-key-1", "target-device-1", "b".repeat(64), id) },
            call = { client, id -> client.fscpV2PrepareD2dTarget(prepareD2dTargetRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SEND_D2D_RECOVERY,
            eventKind = FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT,
            serializer = FscpV2SendD2dRecoveryRequest.serializer(),
            request = sendD2dRecoveryRequest(),
            event = { id -> FscpV2D2dEnvelopeBuiltDto(bundle("recovery"), "recovery-1", id) },
            call = { client, id -> client.fscpV2SendD2dRecovery(sendD2dRecoveryRequest(), requestId = id) },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD,
            eventKind = FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME,
            serializer = FscpV2BootstrapEpochWithPasswordRequest.serializer(),
            request = bootstrapEpochWithPasswordRequest(),
            event = { id -> bootstrappedOutcome(id) },
            call = { client, id ->
                client.fscpV2BootstrapEpochWithPassword(bootstrapEpochWithPasswordRequest(), requestId = id)
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_RESTORE_KEY_BACKUP,
            eventKind = FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME,
            serializer = FscpV2RestoreKeyBackupRequest.serializer(),
            request = FscpV2RestoreKeyBackupRequest("owner-1", "secret", "epoch-1"),
            event = { id ->
                FscpV2BackupOutcomeDto(null, null, 2L, "owner-1", id, FscpV2BackupOutcomeStatus.Restored)
            },
            call = { client, id ->
                client.fscpV2RestoreKeyBackup(
                    FscpV2RestoreKeyBackupRequest("owner-1", "secret", "epoch-1"),
                    requestId = id,
                )
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE,
            eventKind = FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME,
            serializer = FscpV2RotateKeyBackupPassphraseRequest.serializer(),
            request = rotatePassphraseRequest(),
            event = { id ->
                FscpV2BackupOutcomeDto(4L, null, null, "owner-1", id, FscpV2BackupOutcomeStatus.Rotated)
            },
            call = { client, id ->
                client.fscpV2RotateKeyBackupPassphrase(rotatePassphraseRequest(), requestId = id)
            },
        ),
        FscpCase(
            kind = FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_PROOF,
            eventKind = FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF,
            serializer = FscpV2SignDeviceProofRequest.serializer(),
            request = signDeviceProofRequest(),
            event = { id ->
                FscpV2DeviceProofDto("device-1", "sig-ed", "sig-mldsa", "nonce", id, 1_700_000_000L)
            },
            call = { client, id -> client.fscpV2SignDeviceProof(signDeviceProofRequest(), requestId = id) },
        ),
    )

    private fun establishInboundRequest(): FscpV2EstablishInboundRequest =
        FscpV2EstablishInboundRequest(
            ownerUserUuid = "owner-1",
            senderUserUuid = "peer-1",
            senderDeviceUuid = "peer-device-1",
            senderKeyEpochId = "epoch-1",
            senderIdentityDhPublicKeyBase64Url = "identity-dh",
            handshake = handshake,
            receivedSessionId = "session-1",
            initiatorRatchetDhPublicKeyBase64Url = "ratchet",
        )

    private fun safetyNumberRequest(): FscpV2SafetyNumberRequest = FscpV2SafetyNumberRequest(
        "conversation-1",
        identity,
        identity.copy(userUuid = "user-2"),
    )

    private fun sendRetryRequest(): FscpV2SendRetryRequest = FscpV2SendRetryRequest(
        messageUuid = "message-1",
        outcome = FscpV2SendAttemptOutcome.TransportFailure,
        ownerUserUuid = "owner-1",
        regeneratedMessageUuid = "message-2",
    )

    private fun signDeviceApprovalRequest(): FscpV2SignDeviceApprovalRequest =
        FscpV2SignDeviceApprovalRequest(
            approvingDeviceStatus = FscpV2DeviceApproverStatus.Active,
            approvingDeviceUuid = "approver-1",
            keyEpochId = "epoch-1",
            newDeviceKeyId = "new-key-1",
            newDeviceSigningEd25519PublicKeyBase64Url = "new-ed",
            newDeviceSigningMlDsa65PublicKeyBase64Url = "new-mldsa",
            newDeviceUuid = "new-device-1",
            ownerUserUuid = "owner-1",
        )

    private fun applyD2dEnvelopeRequest(): FscpV2ApplyD2dEnvelopeRequest =
        FscpV2ApplyD2dEnvelopeRequest(
            envelope = bundle("envelope"),
            expiresAtUnixSeconds = 1_800_000_000L,
            ownerUserUuid = "owner-1",
            recoveryRequestId = "recovery-1",
            sourceBundle = bundle("source"),
            sourceDeviceUuid = "source-device-1",
        )

    private fun bootstrappedOutcome(id: Long): FscpV2BootstrapOutcomeDto =
        FscpV2BootstrapOutcomeDto(null, "epoch-1", "owner-1", id, FscpV2BootstrapStatus.Bootstrapped)

    private fun prepareD2dTargetRequest(): FscpV2PrepareD2dTargetRequest =
        FscpV2PrepareD2dTargetRequest(
            approveRecord = null,
            approverBundle = null,
            approverStatus = null,
            keyEpochId = "epoch-1",
            targetBundle = bundle("target"),
            targetDeviceKeyId = "target-key-1",
            targetDeviceUuid = "target-device-1",
            targetStatus = FscpV2StoredDeviceStatus.Pending,
            userUuid = "owner-1",
        )

    private fun sendD2dRecoveryRequest(): FscpV2SendD2dRecoveryRequest =
        FscpV2SendD2dRecoveryRequest(
            approveRecord = null,
            approverBundle = null,
            approverStatus = null,
            confirmationHex = "c".repeat(64),
            keyEpochId = "epoch-1",
            ownerUserUuid = "owner-1",
            recoveryRequestId = "recovery-1",
            targetBundle = bundle("target"),
            targetDeviceKeyId = "target-key-1",
            targetDeviceUuid = "target-device-1",
            targetStatus = FscpV2StoredDeviceStatus.Pending,
            userUuid = "owner-1",
        )

    private fun bootstrapEpochWithPasswordRequest(): FscpV2BootstrapEpochWithPasswordRequest =
        FscpV2BootstrapEpochWithPasswordRequest(
            accountPassword = "secret",
            accountRecoverySessionId = null,
            accountState = FscpV2BootstrapFlowState.NotInitialized,
            backupKeyId = "backup-1",
            createdAt = "2025-01-01T00:00:00.000Z",
            deviceUuid = "device-1",
            idempotencyKey = "idempotency-1",
            newKeyEpochId = "epoch-1",
            oneTimePreKeyIds = listOf("opk-1"),
            ownerUserUuid = "owner-1",
            signedPreKeyId = "spk-1",
            updatedAt = "2025-01-01T00:00:00.000Z",
            uxConfirmationId = "confirm-1",
        )

    private fun rotatePassphraseRequest(): FscpV2RotateKeyBackupPassphraseRequest =
        FscpV2RotateKeyBackupPassphraseRequest(
            newPassword = "new-secret",
            oldPassword = "old-secret",
            ownerUserUuid = "owner-1",
            updatedAt = "2025-01-01T00:00:00.000Z",
        )

    private fun signDeviceProofRequest(): FscpV2SignDeviceProofRequest =
        FscpV2SignDeviceProofRequest("POST", "owner-1", "/api/fscp/epoch-check")

    private fun bootstrapResult(): FscpBootstrapResultDto = FscpBootstrapResultDto(
        status = BridgeFscpBootstrapStatus.Ready,
        hasLocalMaterial = true,
        localPubKey = null,
        serverPubKey = null,
        pendingOperation = null,
        failure = null,
    )

    private class FscpCase(
        val kind: Int,
        val eventKind: Int,
        val serializer: KSerializer<*>,
        val request: Any,
        val event: (Long) -> Any,
        val call: suspend (FfiClient, Long) -> FscpOutcome<*>,
    )

    private fun eventSerializer(kind: Int): KSerializer<*> = when (kind) {
        FfiAbi.EVENT_FSCP_BOOTSTRAP -> FscpBootstrapEventDto.serializer()
        FfiAbi.EVENT_FSCP_EPOCH -> FscpEpochEventDto.serializer()
        FfiAbi.EVENT_FSCP_MATERIAL -> FscpMaterialEventDto.serializer()
        FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE -> FscpV2MaterialStateDto.serializer()
        FfiAbi.EVENT_FSCP_V2_SESSION -> FscpV2SessionDto.serializer()
        FfiAbi.EVENT_FSCP_V2_SENT -> FscpV2SentDto.serializer()
        FfiAbi.EVENT_FSCP_V2_RECEIVED, FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW ->
            FscpV2ReceivedDto.serializer()
        FfiAbi.EVENT_FSCP_V2_BUNDLES -> FscpV2DeviceBundlesDto.serializer()
        FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER -> FscpV2SafetyNumberDto.serializer()
        FfiAbi.EVENT_FSCP_V2_SEND_RETRY -> FscpV2SendRetryDto.serializer()
        FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL -> FscpV2DeviceApprovalDto.serializer()
        FfiAbi.EVENT_FSCP_V2_D2D_APPLIED -> FscpV2D2dAppliedDto.serializer()
        FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME -> FscpV2BootstrapOutcomeDto.serializer()
        FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED -> FscpV2D2dTargetPreparedDto.serializer()
        FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT -> FscpV2D2dEnvelopeBuiltDto.serializer()
        FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME -> FscpV2BackupOutcomeDto.serializer()
        FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF -> FscpV2DeviceProofDto.serializer()
        else -> error("unknown FSCP event kind $kind")
    }

    @Suppress("UNCHECKED_CAST")
    private fun runCase(case: FscpCase, index: Int) {
        val transport = FakeTransport()
        transport.onCommand = { _, requestId, _ ->
            val eventPayload = Json.encodeToString(
                eventSerializer(case.eventKind) as KSerializer<Any>,
                case.event(requestId),
            )
            transport.enqueueFrames(
                encodeEvent(case.eventKind, eventPayload),
                encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            FfiAbi.OK
        }
        val requestId = 500L + index
        val outcome = runSubscribed(transport) { client -> case.call(client, requestId) }
        val completed = outcome as? FscpOutcome.Completed<*>
            ?: error("case $index must complete, got $outcome")
        assertEquals(case.event(requestId), completed.value)
        val call = transport.commands.single()
        assertEquals(case.kind, call.kind)
        assertEquals(requestId, call.requestId)
        val expected = Json.parseToJsonElement(
            Json.encodeToString(case.serializer as KSerializer<Any>, case.request),
        )
        val actual = Json.parseToJsonElement(String(requireNotNull(call.payload), Charsets.UTF_8))
        assertEquals("case $index payload must match", expected, actual)
    }

    @Test
    fun `every fscp command maps to its kind payload and typed result`() {
        for ((index, case) in cases.withIndex()) {
            runCase(case, index)
        }
    }

    @Test
    fun `clear and wipe material complete with command completed only`() {
        for ((kind, request) in listOf<Pair<Int, FscpMaterialRequest?>>(
            FfiAbi.COMMAND_FSCP_CLEAR_MATERIAL to FscpMaterialRequest("owner-1"),
            FfiAbi.COMMAND_FSCP_WIPE_MATERIAL to null,
        )) {
            val transport = FakeTransport()
            transport.onCommand = { _, requestId, _ ->
                transport.enqueueFrames(
                    encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                )
                transport.wake()
                FfiAbi.OK
            }
            val outcome = runSubscribed(transport) { client ->
                if (kind == FfiAbi.COMMAND_FSCP_CLEAR_MATERIAL) {
                    client.fscpClearMaterial(request!!, requestId = 77L)
                } else {
                    client.fscpWipeMaterial(requestId = 78L)
                }
            }
            assertEquals(FscpOutcome.Completed(Unit), outcome)
            val call = transport.commands.single()
            assertEquals(kind, call.kind)
            if (request == null) {
                assertNull("wipeMaterial carries no payload", call.payload)
            } else {
                val expected = Json.parseToJsonElement(
                    Json.encodeToString(FscpMaterialRequest.serializer(), request),
                )
                val actual = Json.parseToJsonElement(String(requireNotNull(call.payload), Charsets.UTF_8))
                assertEquals(expected, actual)
            }
        }
    }

    @Test
    fun `rejected host error and identity rebind map to rejected outcomes`() {
        val transport = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(
                            requestId,
                            BridgeCommandStatus.Rejected,
                            FfiAbi.FSCP_IDENTITY_REBIND,
                            "sender identity changed",
                        ),
                    ),
                )
                wake()
                FfiAbi.OK
            }
        }
        val outcome = runSubscribed(transport) { client ->
            client.fscpV2ReceiveDm(receiveDmRequest(), requestId = 61L)
        }
        assertEquals(
            FscpOutcome.Rejected(FfiAbi.FSCP_IDENTITY_REBIND, "sender identity changed"),
            outcome,
        )
    }

    @Test
    fun `synchronous refusal cancelled timeout and unavailable map to closed outcomes`() {
        val refused = FakeTransport().apply { onCommand = { _, _, _ -> FfiAbi.BACKPRESSURE } }
        assertEquals(
            FscpOutcome.Rejected(FfiAbi.BACKPRESSURE, null),
            runSubscribed(refused) { client ->
                client.fscpResolve(
                    FscpResolveRequest("owner-1", null, false, false),
                    requestId = 62L,
                )
            },
        )

        val cancelled = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(requestId, BridgeCommandStatus.Cancelled),
                    ),
                )
                wake()
                FfiAbi.OK
            }
        }
        assertEquals(
            FscpOutcome.Cancelled,
            runSubscribed(cancelled) { client ->
                client.fscpMaterialStatus(FscpMaterialRequest("owner-1"), requestId = 63L)
            },
        )

        val timedOut = FakeTransport()
        assertEquals(
            FscpOutcome.TimedOut,
            runSubscribed(timedOut) { client ->
                client.fscpCheckEpoch(FscpCheckEpochRequest(0L, 0L), timeoutMs = 100, requestId = 64L)
            },
        )
        assertEquals(listOf(64L), timedOut.cancelledIds)

        val unavailable = FakeTransport().apply { availableValue = false }
        val client = FfiClient(unavailable)
        assertEquals(
            FscpOutcome.Unavailable,
            runBlocking { client.fscpWipeMaterial() },
        )
    }

    @Test
    fun `typed event for another request id leaves the command rejected`() {
        val transport = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER,
                        Json.encodeToString(
                            FscpV2SafetyNumberDto.serializer(),
                            FscpV2SafetyNumberDto(requestId + 1, "d".repeat(128)),
                        ),
                    ),
                    encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                )
                wake()
                FfiAbi.OK
            }
        }
        val outcome = runSubscribed(transport) { client ->
            client.fscpV2SafetyNumber(
                FscpV2SafetyNumberRequest("conversation-1", identity, identity),
                requestId = 65L,
            )
        }
        assertEquals(
            FscpOutcome.Rejected(null, "typed result missing before command.completed"),
            outcome,
        )
    }

    @Test
    fun `decodeEvent decodes every fscp event kind and keeps unknown payloads raw`() {
        val client = FfiClient(FakeTransport())
        val frames = listOf(
            FfiAbi.EVENT_FSCP_BOOTSTRAP to
                FscpBootstrapEventDto(1L, bootstrapResult(), null, null, null),
            FfiAbi.EVENT_FSCP_EPOCH to
                FscpEpochEventDto(1L, BridgeFscpEpochStatus.ReUnlockRequired, 4L, 9L),
            FfiAbi.EVENT_FSCP_MATERIAL to
                FscpMaterialEventDto(1L, "owner-1", false, null, false),
            FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE to
                FscpV2MaterialStateDto(1L, "owner-1", "device-1", "epoch-1", "key-1", true),
            FfiAbi.EVENT_FSCP_V2_SESSION to FscpV2SessionDto(1L, "session-1", handshake),
            FfiAbi.EVENT_FSCP_V2_SENT to FscpV2SentDto(1L, "message-1", "fscp2:wire"),
            FfiAbi.EVENT_FSCP_V2_RECEIVED to
                FscpV2ReceivedDto(1L, FscpV2ReceiveOutcome.Stored, "{}", null, null, null),
            FfiAbi.EVENT_FSCP_V2_BUNDLES to
                FscpV2DeviceBundlesDto(1L, bundle("pending"), bundle("active")),
            FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER to FscpV2SafetyNumberDto(1L, "e".repeat(128)),
            FfiAbi.EVENT_FSCP_V2_SEND_RETRY to
                FscpV2SendRetryDto(1L, FscpV2SendRetryAction.Rebuild, null, "message-1", "message-2", null),
            FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL to
                FscpV2DeviceApprovalDto("mldsa", "ed", "device-1", 1L),
            FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW to
                FscpV2ReceivedDto(1L, FscpV2ReceiveOutcome.Opened, "{\"text\":\"hi\"}", null, null, null),
            FfiAbi.EVENT_FSCP_V2_D2D_APPLIED to FscpV2D2dAppliedDto(1L, "recovery-1", 1L),
            FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME to
                FscpV2BootstrapOutcomeDto(null, "epoch-1", "owner-1", 1L, FscpV2BootstrapStatus.Bootstrapped),
            FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED to
                FscpV2D2dTargetPreparedDto("key-1", "device-1", "f".repeat(64), 1L),
            FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT to
                FscpV2D2dEnvelopeBuiltDto(bundle("recovery"), "recovery-1", 1L),
            FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME to
                FscpV2BackupOutcomeDto(3L, null, null, "owner-1", 1L, FscpV2BackupOutcomeStatus.Rotated),
            FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF to
                FscpV2DeviceProofDto("device-1", "ed", "mldsa", "nonce", 1L, 1_700_000_000L),
        )
        val serializers = listOf(
            FscpBootstrapEventDto.serializer(),
            FscpEpochEventDto.serializer(),
            FscpMaterialEventDto.serializer(),
            FscpV2MaterialStateDto.serializer(),
            FscpV2SessionDto.serializer(),
            FscpV2SentDto.serializer(),
            FscpV2ReceivedDto.serializer(),
            FscpV2DeviceBundlesDto.serializer(),
            FscpV2SafetyNumberDto.serializer(),
            FscpV2SendRetryDto.serializer(),
            FscpV2DeviceApprovalDto.serializer(),
            FscpV2ReceivedDto.serializer(),
            FscpV2D2dAppliedDto.serializer(),
            FscpV2BootstrapOutcomeDto.serializer(),
            FscpV2D2dTargetPreparedDto.serializer(),
            FscpV2D2dEnvelopeBuiltDto.serializer(),
            FscpV2BackupOutcomeDto.serializer(),
            FscpV2DeviceProofDto.serializer(),
        )
        assertEquals(frames.size, serializers.size)
        for ((index, pair) in frames.withIndex()) {
            val (kind, value) = pair
            val payload = Json.encodeToString(serializers[index] as KSerializer<Any>, value as Any)
            val decoded = client.decodeEvent(
                FfiFrame(kind = kind, generation = 1L, payloadVersion = 1, payload = payload),
            )
            assertTrue("kind $kind must decode to Fscp", decoded is FfiEvent.Fscp)
        }
        val unknown = client.decodeEvent(
            FfiFrame(kind = 31, generation = 1L, payloadVersion = 1, payload = "{}"),
        )
        assertEquals(FfiEvent.Unknown(31, "{}"), unknown)
    }

    @Test
    fun `fscp payloads carry no token private key or password echo fields`() {
        val forbiddenRequestKeys = setOf(
            "accessToken",
            "refreshToken",
            "token",
            "tokenType",
            "authorization",
            "cookie",
            "dpop",
            "privateKey",
            "agreementPrivateKey",
            "signingPrivateKey",
            "secret",
        )
        val forbiddenResultKeys = forbiddenRequestKeys + setOf(
            "password",
            "accountPassword",
            "oldPassword",
            "newPassword",
        )
        fun keysOf(element: JsonElement, out: MutableSet<String>) {
            when (element) {
                is JsonObject -> element.forEach { (key, value) ->
                    out.add(key)
                    keysOf(value, out)
                }
                is kotlinx.serialization.json.JsonArray -> element.forEach { keysOf(it, out) }
                else -> Unit
            }
        }
        fun assertNoKeys(json: String, forbidden: Set<String>, label: String) {
            val keys = HashSet<String>()
            keysOf(Json.parseToJsonElement(json), keys)
            val leaked = keys.filter { it in forbidden }
            assertTrue("$label leaked forbidden fields: $leaked", leaked.isEmpty())
        }
        for ((index, case) in cases.withIndex()) {
            assertNoKeys(
                Json.encodeToString(case.serializer as KSerializer<Any>, case.request),
                forbiddenRequestKeys,
                "request case $index",
            )
        }
        // Result DTOs carry public halves only; no password, token or plaintext echo.
        val results = listOf(
            Json.encodeToString(
                FscpBootstrapEventDto.serializer(),
                FscpBootstrapEventDto(1L, bootstrapResult(), null, null, null),
            ),
            Json.encodeToString(
                FscpV2ReceivedDto.serializer(),
                FscpV2ReceivedDto(1L, FscpV2ReceiveOutcome.Opened, "{\"text\":\"hi\"}", null, null, null),
            ),
            Json.encodeToString(
                FscpV2BackupOutcomeDto.serializer(),
                FscpV2BackupOutcomeDto(null, null, 1L, "owner-1", 1L, FscpV2BackupOutcomeStatus.Restored),
            ),
            Json.encodeToString(
                FscpV2SafetyNumberDto.serializer(),
                FscpV2SafetyNumberDto(1L, "a".repeat(128)),
            ),
            Json.encodeToString(
                FscpV2DeviceApprovalDto.serializer(),
                FscpV2DeviceApprovalDto("mldsa", "ed", "device-1", 1L),
            ),
            Json.encodeToString(
                FscpV2DeviceProofDto.serializer(),
                FscpV2DeviceProofDto("device-1", "ed", "mldsa", "nonce", 1L, 1_700_000_000L),
            ),
        )
        for ((index, json) in results.withIndex()) {
            assertNoKeys(json, forbiddenResultKeys, "result $index")
        }
        // Password inputs are transient request fields only; the strict JSON never echoes them.
        val resolved = Json.parseToJsonElement(
            Json.encodeToString(
                FscpResolveRequest.serializer(),
                FscpResolveRequest("owner-1", "secret", false, false),
            ),
        ).jsonObject
        assertEquals(JsonPrimitive("secret"), resolved["accountPassword"])
        assertFalse(resolved.containsKey("privateKey"))
    }
}
