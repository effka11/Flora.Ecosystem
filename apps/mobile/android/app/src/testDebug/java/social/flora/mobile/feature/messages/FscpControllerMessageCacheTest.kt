package social.flora.mobile.feature.messages

import java.util.Base64
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiAbi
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
import social.flora.ffi.contracts.FscpV2D2dAppliedDto
import social.flora.ffi.contracts.FscpV2DeviceApprovalDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2MaterialEnsureRequest
import social.flora.ffi.contracts.FscpV2MaterialStateDto
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveDmRequest
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2RestoreKeyBackupRequest
import social.flora.ffi.contracts.FscpV2RotateKeyBackupPassphraseRequest
import social.flora.ffi.contracts.FscpV2SafetyNumberDto
import social.flora.ffi.contracts.FscpV2SafetyNumberRequest
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SendRetryRequest
import social.flora.ffi.contracts.FscpV2SentDto
import social.flora.ffi.contracts.FscpV2SessionDto
import social.flora.ffi.contracts.FscpV2SignDeviceApprovalRequest

class FscpControllerMessageCacheTest {
    private val owner = "00000000-0000-4000-8000-000000000599"
    private val peer = "00000000-0000-4000-8000-000000000511"
    private val device = "00000000-0000-4000-8000-000000000591"

    private class RecordingGateway : FscpCommandGateway {
        var previewResult: FscpOutcome<FscpV2ReceivedDto> = FscpOutcome.Unavailable
        var receiveResult: FscpOutcome<FscpV2ReceivedDto> = FscpOutcome.Unavailable
        val previewRequests = mutableListOf<FscpV2ReceiveDmRequest>()
        val receiveRequests = mutableListOf<FscpV2ReceiveDmRequest>()

        override suspend fun resolve(request: FscpResolveRequest): FscpOutcome<FscpBootstrapEventDto> =
            FscpOutcome.Unavailable

        override suspend fun syncOnLogin(
            request: FscpSyncOnLoginRequest,
        ): FscpOutcome<FscpBootstrapEventDto> = FscpOutcome.Unavailable

        override suspend fun clearMaterial(request: FscpMaterialRequest): FscpOutcome<Unit> =
            FscpOutcome.Unavailable

        override suspend fun rotateKeyBackupPassphrase(
            request: FscpV2RotateKeyBackupPassphraseRequest,
        ): FscpOutcome<FscpV2BackupOutcomeDto> = FscpOutcome.Unavailable

        override suspend fun safetyNumber(
            request: FscpV2SafetyNumberRequest,
        ): FscpOutcome<FscpV2SafetyNumberDto> = FscpOutcome.Unavailable

        override suspend fun sendDm(request: FscpV2SendDmRequest): FscpOutcome<FscpV2SentDto> =
            FscpOutcome.Unavailable

        override suspend fun receiveDm(
            request: FscpV2ReceiveDmRequest,
        ): FscpOutcome<FscpV2ReceivedDto> {
            receiveRequests += request
            return receiveResult
        }

        override suspend fun receiveDmPreview(
            request: FscpV2ReceiveDmRequest,
        ): FscpOutcome<FscpV2ReceivedDto> {
            previewRequests += request
            return previewResult
        }

        override suspend fun sendRetry(
            request: FscpV2SendRetryRequest,
        ): FscpOutcome<FscpV2SendRetryDto> = FscpOutcome.Unavailable

        override suspend fun signDeviceApproval(
            request: FscpV2SignDeviceApprovalRequest,
        ): FscpOutcome<FscpV2DeviceApprovalDto> = FscpOutcome.Unavailable

        override suspend fun deviceBundles(
            request: FscpV2DeviceBundlesRequest,
        ): FscpOutcome<FscpV2DeviceBundlesDto> = FscpOutcome.Unavailable

        override suspend fun materialEnsure(
            request: FscpV2MaterialEnsureRequest,
        ): FscpOutcome<FscpV2MaterialStateDto> = FscpOutcome.Unavailable

        override suspend fun restoreKeyBackup(
            request: FscpV2RestoreKeyBackupRequest,
        ): FscpOutcome<FscpV2BackupOutcomeDto> = FscpOutcome.Unavailable

        override suspend fun bootstrapEpoch(
            request: FscpV2BootstrapEpochRequest,
        ): FscpOutcome<FscpV2BootstrapOutcomeDto> = FscpOutcome.Unavailable

        override suspend fun bootstrapEpochWithPassword(
            request: FscpV2BootstrapEpochWithPasswordRequest,
        ): FscpOutcome<FscpV2BootstrapOutcomeDto> = FscpOutcome.Unavailable

        override suspend fun applyD2dEnvelope(
            request: FscpV2ApplyD2dEnvelopeRequest,
        ): FscpOutcome<FscpV2D2dAppliedDto> = FscpOutcome.Unavailable

        override suspend fun establishOutbound(
            request: FscpV2EstablishOutboundRequest,
        ): FscpOutcome<FscpV2SessionDto> = FscpOutcome.Unavailable
    }

    private fun wire(tag: String): String {
        val json = buildJsonObject {
            put("senderUserUuid", peer)
            put("senderDeviceUuid", device)
            put("tag", tag)
        }
        return "fscp2:" + Base64.getUrlEncoder().withoutPadding()
            .encodeToString(json.toString().toByteArray(Charsets.UTF_8))
    }

    private fun received(
        outcome: FscpV2ReceiveOutcome,
        plaintext: String?,
    ) = FscpV2ReceivedDto(
        requestId = 1L,
        outcome = outcome,
        plaintextJson = plaintext,
        rejection = null,
        identityVerdict = null,
        senderIdentity = null,
    )

    private fun textPlaintext(text: String): String =
        fscpTextPlaintextJson(text, "2025-12-20T12:00:00.000Z").toString()

    @Test
    fun `repeated loadPreview of the same wire uses the preview cache`() = runBlocking {
        val gateway = RecordingGateway().apply {
            previewResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("cached preview")),
            )
        }
        val controller = FscpController.forTest(gateway = gateway, ownerProvider = { owner })
        val wire = wire("preview")

        assertEquals(FscpPreviewUiState.Ready("cached preview"), controller.loadPreview(owner, wire))
        assertEquals(FscpPreviewUiState.Ready("cached preview"), controller.loadPreview(owner, wire))

        assertEquals(1, gateway.previewRequests.size)
        assertTrue(gateway.receiveRequests.isEmpty())
        assertEquals(FscpPreviewStatus.READY, controller.state.value.preview)
    }

    @Test
    fun `preview cache hit skips the gateway and never calls receiveDm`() = runBlocking {
        val gateway = RecordingGateway()
        val cache = FscpMessageCache()
        cache.putPreview(owner, wire("shared"), FscpPreviewUiState.Ready("from cache"))
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )

        assertEquals(
            FscpPreviewUiState.Ready("from cache"),
            controller.loadPreview(owner, wire("shared")),
        )
        assertTrue(gateway.previewRequests.isEmpty())
        assertTrue(gateway.receiveRequests.isEmpty())
        assertEquals(FscpPreviewStatus.READY, controller.state.value.preview)
    }

    @Test
    fun `preview cache is shared across controllers built with the same cache`() = runBlocking {
        val gateway = RecordingGateway().apply {
            previewResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("shared")),
            )
        }
        val cache = FscpMessageCache()
        val first = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val second = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("cross-controller")

        assertEquals(FscpPreviewUiState.Ready("shared"), first.loadPreview(owner, wire))
        assertEquals(FscpPreviewUiState.Ready("shared"), second.loadPreview(owner, wire))

        assertEquals(1, gateway.previewRequests.size)
        assertEquals(FscpPreviewStatus.READY, second.state.value.preview)
    }

    @Test
    fun `forTest default caches stay local to each controller`() = runBlocking {
        val gateway = RecordingGateway().apply {
            previewResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("local")),
            )
            receiveResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("local")),
            )
        }
        val first = FscpController.forTest(gateway = gateway, ownerProvider = { owner })
        val second = FscpController.forTest(gateway = gateway, ownerProvider = { owner })
        val wire = wire("default-cache")

        assertEquals(FscpPreviewUiState.Ready("local"), first.loadPreview(owner, wire))
        assertEquals(FscpPreviewUiState.Ready("local"), second.loadPreview(owner, wire))
        assertEquals(2, gateway.previewRequests.size)

        first.receiveWire(owner, wire)
        second.receiveWire(owner, wire)
        assertEquals(2, gateway.receiveRequests.size)
    }

    @Test
    fun `failed preview is not cached and the next call retries the gateway`() = runBlocking {
        val gateway = RecordingGateway()
        val cache = FscpMessageCache()
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("failed-preview")

        gateway.previewResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "boom")
        assertEquals(FscpPreviewUiState.Failed, controller.loadPreview(owner, wire))
        assertNull(cache.getPreview(owner, wire))

        gateway.previewResult = FscpOutcome.Completed(
            received(FscpV2ReceiveOutcome.Opened, textPlaintext("recovered")),
        )
        assertEquals(FscpPreviewUiState.Ready("recovered"), controller.loadPreview(owner, wire))
        assertEquals(2, gateway.previewRequests.size)
        assertEquals(FscpPreviewUiState.Ready("recovered"), cache.getPreview(owner, wire))
    }

    @Test
    fun `repeated receiveWire returns cached opened content without calling gateway`() = runBlocking {
        val gateway = RecordingGateway().apply {
            receiveResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("hello")),
            )
        }
        val controller = FscpController.forTest(gateway = gateway, ownerProvider = { owner })
        val wire = wire("receive")

        val first = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened
        val second = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened

        assertEquals("hello", first.text)
        assertEquals(first, second)
        assertEquals(peer, second.senderUserUuid)
        assertEquals(device, second.senderDeviceUuid)
        assertEquals(1, gateway.receiveRequests.size)
        assertTrue(gateway.previewRequests.isEmpty())
        assertFalse(controller.state.value.toString().contains("hello"))
    }

    @Test
    fun `successful receiveWire fills the preview cache without a preview call`() = runBlocking {
        val gateway = RecordingGateway().apply {
            receiveResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Stored, textPlaintext("from receive")),
            )
        }
        val cache = FscpMessageCache()
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("receive-preview")

        controller.receiveWire(owner, wire)

        assertEquals(FscpPreviewUiState.Ready("from receive"), cache.getPreview(owner, wire))
        assertEquals(FscpPreviewUiState.Ready("from receive"), controller.loadPreview(owner, wire))
        assertTrue(gateway.previewRequests.isEmpty())
        assertEquals(FscpPreviewStatus.READY, controller.state.value.preview)
    }

    @Test
    fun `preview cache is never a source for receiveWire`() = runBlocking {
        val gateway = RecordingGateway().apply {
            previewResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("preview only")),
            )
            receiveResult = FscpOutcome.Completed(
                received(FscpV2ReceiveOutcome.Opened, textPlaintext("real receive")),
            )
        }
        val cache = FscpMessageCache()
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("separate-stores")

        assertEquals(FscpPreviewUiState.Ready("preview only"), controller.loadPreview(owner, wire))
        assertEquals(1, gateway.previewRequests.size)
        assertNull(cache.getReceived(owner, wire))

        val opened = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened
        assertEquals("real receive", opened.text)
        assertEquals(1, gateway.receiveRequests.size)
    }

    @Test
    fun `failed receive is not cached and retries the gateway`() = runBlocking {
        val gateway = RecordingGateway()
        val cache = FscpMessageCache()
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("failed-receive")

        gateway.receiveResult = FscpOutcome.Rejected(FfiAbi.FSCP_ERROR, "cannot open")
        assertEquals(FscpReceiveUiOutcome.Failed, controller.receiveWire(owner, wire))
        assertEquals(FscpReceiveUiOutcome.Failed, controller.receiveWire(owner, wire))
        assertEquals(2, gateway.receiveRequests.size)
        assertNull(cache.getReceived(owner, wire))

        gateway.receiveResult = FscpOutcome.Completed(
            received(FscpV2ReceiveOutcome.Opened, textPlaintext("opened")),
        )
        val opened = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened
        assertEquals("opened", opened.text)
        assertEquals(3, gateway.receiveRequests.size)
        val cached = controller.receiveWire(owner, wire) as FscpReceiveUiOutcome.Opened
        assertEquals("opened", cached.text)
        assertEquals(3, gateway.receiveRequests.size)
    }

    @Test
    fun `rebind receive is not cached and retries the gateway`() = runBlocking {
        val gateway = RecordingGateway().apply {
            receiveResult = FscpOutcome.Rejected(FfiAbi.FSCP_IDENTITY_REBIND, "rebind")
        }
        val cache = FscpMessageCache()
        val controller = FscpController.forTest(
            gateway = gateway,
            ownerProvider = { owner },
            messageCache = cache,
        )
        val wire = wire("rebind")

        assertEquals(
            FscpReceiveUiOutcome.Rebind,
            controller.receiveWire(owner, wire, peerUserUuid = peer),
        )
        assertEquals(
            FscpReceiveUiOutcome.Rebind,
            controller.receiveWire(owner, wire, peerUserUuid = peer),
        )
        assertEquals(2, gateway.receiveRequests.size)
        assertNull(cache.getReceived(owner, wire))
        assertNull(cache.getPreview(owner, wire))
    }
}
