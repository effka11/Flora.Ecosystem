package social.flora.mobile.feature.messages

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2HandshakeDto
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SessionDto

class FscpV2SendPlannerTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val localDevice = "22222222-2222-4222-8222-222222222222"
    private val localDeviceKey = "device-key-local"
    private val otherDevice = "33333333-3333-4333-8333-333333333333"
    private val otherDeviceKey = "device-key-other"
    private val peer = "44444444-4444-4444-8444-444444444444"
    private val peerDeviceA = "55555555-5555-4555-8555-555555555555"
    private val peerDeviceAKey = "peer-key-a"
    private val peerDeviceB = "66666666-6666-4666-8666-666666666666"
    private val peerDeviceBKey = "peer-key-b"
    private val ownEpoch = "77777777-7777-4777-8777-777777777777"
    private val peerEpoch = "88888888-8888-4888-8888-888888888888"
    private val conversation = "99999999-9999-4999-8999-999999999999"
    private val message = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    private val messageKey = "message-key-1"
    private val createdAt = "2026-12-07T10:00:00.000Z"
    private val leaseExpiresAt = "2026-12-07T23:59:59.000Z"
    private val nowMillis = parseFscpV2IsoUtcMillis("2026-12-07T12:00:00.000Z")!!

    private class FakeSendCommands : FscpV2SendCommands {
        var bundlesResult: FscpOutcome<FscpV2DeviceBundlesDto> = FscpOutcome.Unavailable
        var establishHandler: suspend (FscpV2EstablishOutboundRequest) -> FscpOutcome<FscpV2SessionDto> = {
            FscpOutcome.Unavailable
        }
        val bundlesRequests = mutableListOf<FscpV2DeviceBundlesRequest>()
        val establishRequests = mutableListOf<FscpV2EstablishOutboundRequest>()

        override suspend fun deviceBundles(
            request: FscpV2DeviceBundlesRequest,
        ): FscpOutcome<FscpV2DeviceBundlesDto> {
            bundlesRequests += request
            return bundlesResult
        }

        override suspend fun establishOutbound(
            request: FscpV2EstablishOutboundRequest,
        ): FscpOutcome<FscpV2SessionDto> {
            establishRequests += request
            return establishHandler(request)
        }
    }

    private inner class Harness(
        ownDevices: List<FscpV2DeviceRef> = listOf(
            FscpV2DeviceRef(localDevice, localDeviceKey),
            FscpV2DeviceRef(otherDevice, otherDeviceKey),
        ),
        peerDevices: List<FscpV2DeviceRef> = listOf(
            FscpV2DeviceRef(peerDeviceA, peerDeviceAKey),
            FscpV2DeviceRef(peerDeviceB, peerDeviceBKey),
        ),
        deviceProvider: (String) -> String = { localDevice },
    ) {
        var ownDevicesRead: FscpV2DeviceListRead = FscpV2DeviceListRead.Ok(ownEpoch, ownDevices)
        var peerDevicesRead: FscpV2DeviceListRead = FscpV2DeviceListRead.Ok(peerEpoch, peerDevices)
        var leaseHandler: (FscpV2PreKeyLeaseRequest) -> FscpV2PreKeyLeaseResult = ::defaultLease
        val commands = FakeSendCommands().apply {
            bundlesResult = FscpOutcome.Completed(
                fscpV2BundlesDto(active = bundle(owner, localDevice, ownEpoch, localDeviceKey)),
            )
            establishHandler = { request ->
                FscpOutcome.Completed(
                    FscpV2SessionDto(
                        requestId = 1L,
                        sessionId = "session-" + request.recipientOneTimePreKeyId,
                        handshake = FscpV2HandshakeDto(
                            recipientDeviceKeyId = "recipient-key",
                            recipientSignedPreKeyId = "signed-key",
                            recipientOneTimePreKeyId = request.recipientOneTimePreKeyId,
                            ephemeralPublicKeyBase64Url = "ephemeral",
                            mlKemCiphertextBase64Url = "ciphertext",
                        ),
                    ),
                )
            }
        }
        val api = FakeFscpV2Api().apply {
            deviceListHandler = { user ->
                when (user) {
                    owner -> ownDevicesRead
                    peer -> peerDevicesRead
                    else -> FscpV2DeviceListRead.Failed(404, "messaging.e2e.users.not_found")
                }
            }
            leaseHandler = { request -> this@Harness.leaseHandler(request) }
        }
        private var idemCounter = 0
        val planner = FscpV2SendPlanner(
            commands = commands,
            api = api,
            deviceUuidProvider = deviceProvider,
            newIdempotencyKey = { "idem-${++idemCounter}" },
            nowMillis = { nowMillis },
            sessionCache = FscpV2SessionCache(),
        )
    }

    private fun bundle(
        userUuid: String,
        deviceUuid: String,
        keyEpochId: String,
        deviceKeyId: String,
        oneTimePreKeys: List<String> = emptyList(),
    ): JsonObject = buildJsonObject {
        put("userUuid", userUuid)
        put("deviceUuid", deviceUuid)
        put("keyEpochId", keyEpochId)
        put("deviceKeyId", deviceKeyId)
        put("bundleRevision", 1)
        put("oneTimePreKeys", buildJsonArray { oneTimePreKeys.forEach { add(JsonPrimitive(it)) } })
    }

    private fun defaultLease(request: FscpV2PreKeyLeaseRequest): FscpV2PreKeyLeaseResult {
        val epoch = if (normalizeFscpV2Id(request.recipientUserUuid) == owner) ownEpoch else peerEpoch
        return FscpV2PreKeyLeaseResult.Ok(
            deviceKeyBundle = bundle(
                userUuid = request.recipientUserUuid,
                deviceUuid = request.recipientDeviceUuid,
                keyEpochId = epoch,
                deviceKeyId = request.recipientDeviceKeyId,
            ),
            lease = FscpV2PreKeyLeaseDescriptor(
                leaseId = "lease-" + request.recipientDeviceUuid,
                reservedByDeviceUuid = request.deviceUuid,
                expiresAt = leaseExpiresAt,
                preKeyId = "opk-" + request.recipientDeviceUuid,
            ),
        )
    }

    private suspend fun planOutcome(
        planner: FscpV2SendPlanner,
        recipient: String = peer,
        text: String = "hello",
        ownerUserUuid: String = owner,
        conversationUuid: String = conversation,
        messageUuid: String = message,
        messageKeyId: String = messageKey,
        clientCreatedAt: String = createdAt,
    ): FscpSendPlanOutcome = planner.plan(
        ownerUserUuid = ownerUserUuid,
        conversationUuid = conversationUuid,
        recipientUserUuid = recipient,
        text = text,
        messageUuid = messageUuid,
        messageKeyId = messageKeyId,
        clientCreatedAt = clientCreatedAt,
    )

    private suspend fun plan(
        planner: FscpV2SendPlanner,
        recipient: String = peer,
        text: String = "hello",
        ownerUserUuid: String = owner,
        conversationUuid: String = conversation,
        messageUuid: String = message,
        messageKeyId: String = messageKey,
        clientCreatedAt: String = createdAt,
    ): FscpV2SendDmRequest? =
        (planOutcome(
            planner = planner,
            recipient = recipient,
            text = text,
            ownerUserUuid = ownerUserUuid,
            conversationUuid = conversationUuid,
            messageUuid = messageUuid,
            messageKeyId = messageKeyId,
            clientCreatedAt = clientCreatedAt,
        ) as? FscpSendPlanOutcome.Ready)?.request

    @Test
    fun `planPlaintext keeps the prepared media plaintext untouched`() = runBlocking {
        val harness = Harness()
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "01a2bc65-862d-5273-a383-c99e75d4a77a")
                            put(
                                "encryption",
                                buildJsonObject {
                                    put("version", 2)
                                    put("algorithm", "xchacha20-poly1305-stream")
                                    put("keyBase64Url", "k")
                                    put("headerBase64Url", "h")
                                    put("chunkSize", 65536)
                                    put("size", 66)
                                },
                            )
                        },
                    )
                },
            )
            put("clientCreatedAt", createdAt)
            put("frankingKeyBase64Url", JsonNull)
        }
        val outcome = harness.planner.planPlaintext(
            ownerUserUuid = owner,
            conversationUuid = conversation,
            recipientUserUuid = peer,
            plaintext = plaintext,
            messageUuid = message,
            messageKeyId = messageKey,
            clientCreatedAt = createdAt,
        )
        val request = (outcome as FscpSendPlanOutcome.Ready).request
        assertEquals(plaintext, request.plaintext)
        assertEquals(createdAt, request.createdAt)
        assertEquals(message, request.messageUuid)
    }

    @Test
    fun `composes non-self send with peer devices, self copy and canonical recipients`() = runBlocking {
        val harness = Harness()
        val planned = plan(harness.planner)
        assertNotNull(planned)
        val request = planned!!

        assertEquals(listOf(owner), harness.commands.bundlesRequests.map { it.ownerUserUuid })
        assertEquals(listOf(owner, peer), harness.api.deviceListRequests)
        assertEquals(
            listOf(
                FscpV2PreKeyLeaseRequest(
                    keyEpochId = ownEpoch,
                    deviceUuid = localDevice,
                    recipientUserUuid = peer,
                    recipientDeviceUuid = peerDeviceA,
                    recipientDeviceKeyId = peerDeviceAKey,
                    idempotencyKey = "idem-1",
                ),
                FscpV2PreKeyLeaseRequest(
                    keyEpochId = ownEpoch,
                    deviceUuid = localDevice,
                    recipientUserUuid = peer,
                    recipientDeviceUuid = peerDeviceB,
                    recipientDeviceKeyId = peerDeviceBKey,
                    idempotencyKey = "idem-2",
                ),
                FscpV2PreKeyLeaseRequest(
                    keyEpochId = ownEpoch,
                    deviceUuid = localDevice,
                    recipientUserUuid = owner,
                    recipientDeviceUuid = otherDevice,
                    recipientDeviceKeyId = otherDeviceKey,
                    idempotencyKey = "idem-3",
                ),
            ),
            harness.api.leaseRequests,
        )

        assertEquals(owner, request.ownerUserUuid)
        assertEquals(conversation, request.conversationUuid)
        assertEquals(ownEpoch, request.keyEpochId)
        assertEquals(message, request.messageUuid)
        assertEquals(messageKey, request.messageKeyId)
        assertEquals(owner, request.senderUserUuid)
        assertEquals(localDevice, request.senderDeviceUuid)
        assertEquals(createdAt, request.createdAt)
        assertNull(request.senderDeviceKeyBundle)
        assertNull(request.frankTagBase64Url)
        assertTrue(request.senderOtherEpochDevices.isEmpty())
        assertEquals(
            listOf(
                FscpV2DeviceRef(localDevice, localDeviceKey),
                FscpV2DeviceRef(otherDevice, otherDeviceKey),
            ),
            request.senderDevices.map { FscpV2DeviceRef(it.deviceUuid, it.deviceKeyId) },
        )
        assertTrue(request.senderDevices.all { it.userUuid == owner })
        assertEquals(
            listOf(
                FscpV2DeviceRef(peerDeviceA, peerDeviceAKey),
                FscpV2DeviceRef(peerDeviceB, peerDeviceBKey),
            ),
            request.receiverDevices.map { FscpV2DeviceRef(it.deviceUuid, it.deviceKeyId) },
        )
        assertTrue(request.receiverDevices.all { it.userUuid == peer })

        assertEquals("blocks", (request.plaintext["type"] as JsonPrimitive).content)
        assertEquals(2, (request.plaintext["version"] as JsonPrimitive).content.toInt())
        val blocks = request.plaintext["blocks"] as JsonArray
        assertEquals(1, blocks.size)
        val block = blocks.single() as JsonObject
        assertEquals("text", (block["kind"] as JsonPrimitive).content)
        assertEquals("hello", (block["body"] as JsonPrimitive).content)
        assertEquals(createdAt, (request.plaintext["clientCreatedAt"] as JsonPrimitive).content)
        assertEquals(JsonNull, request.plaintext["frankingKeyBase64Url"])

        // Canonical `(userUuid, deviceUuid)` order: owner self-copy first, then peer devices.
        assertEquals(
            listOf(owner to otherDevice, peer to peerDeviceA, peer to peerDeviceB),
            request.recipients.map { it.userUuid to it.deviceUuid },
        )
        assertEquals(
            listOf("opk-$otherDevice", "opk-$peerDeviceA", "opk-$peerDeviceB"),
            harness.commands.establishRequests.map { it.recipientOneTimePreKeyId },
        )
        assertEquals(
            listOf("session-opk-$otherDevice", "session-opk-$peerDeviceA", "session-opk-$peerDeviceB"),
            request.recipients.map { it.sessionId },
        )
        assertTrue(request.recipients.all { it.handshake != null })
        assertEquals(
            listOf(otherDeviceKey, peerDeviceAKey, peerDeviceBKey),
            request.recipients.map { it.recipientDeviceKeyId },
        )
        assertEquals(
            bundle(owner, otherDevice, ownEpoch, otherDeviceKey),
            Json.parseToJsonElement(harness.commands.establishRequests[0].recipientDeviceBundleJson),
        )
        assertEquals(owner, harness.commands.establishRequests[0].ownerUserUuid)
    }

    @Test
    fun `reuses cached sessions with null handshake on the second send`() = runBlocking {
        val harness = Harness()
        val first = plan(harness.planner)
        assertNotNull(first)
        assertEquals(3, harness.commands.establishRequests.size)

        val second = plan(harness.planner)
        assertNotNull(second)
        assertEquals(3, harness.commands.establishRequests.size)
        assertEquals(3, harness.api.leaseRequests.size)
        assertTrue(second!!.recipients.all { it.handshake == null })
        assertEquals(
            first!!.recipients.map { it.sessionId },
            second.recipients.map { it.sessionId },
        )
    }

    @Test
    fun `falls back to the published bundle with the signed pre-key when the lease is denied`() = runBlocking {
        val harness = Harness()
        harness.leaseHandler = { request ->
            if (request.recipientDeviceUuid == peerDeviceA) {
                FscpV2PreKeyLeaseResult.Failed(
                    400,
                    "messaging.e2e.devices.prekey_lease_request_invalid",
                )
            } else {
                defaultLease(request)
            }
        }
        val fallbackBundle = bundle(peer, peerDeviceA, peerEpoch, peerDeviceAKey)
        harness.api.publishedBundleHandler = { user, device ->
            if (user == peer && device == peerDeviceA) {
                FscpV2PublishedBundleRead.Ok(fallbackBundle)
            } else {
                FscpV2PublishedBundleRead.Failed(404, "not_found")
            }
        }

        val request = plan(harness.planner)

        assertNotNull(request)
        assertEquals(3, harness.api.leaseRequests.size)
        assertEquals(listOf(peer to peerDeviceA), harness.api.publishedBundleRequests)
        assertEquals(3, harness.commands.establishRequests.size)
        val fallbackEstablish = harness.commands.establishRequests.first {
            it.recipientOneTimePreKeyId == null
        }
        assertNull(fallbackEstablish.recipientOneTimePreKeyId)
        assertEquals(
            fallbackBundle,
            Json.parseToJsonElement(fallbackEstablish.recipientDeviceBundleJson),
        )
        val recipientA = request!!.recipients.first { it.deviceUuid == peerDeviceA }
        assertEquals("session-null", recipientA.sessionId)
        assertNull(recipientA.handshake!!.recipientOneTimePreKeyId)
    }

    @Test
    fun `falls back on a 429 lease rate limit without a code`() = runBlocking {
        val harness = Harness()
        harness.leaseHandler = { request ->
            if (request.recipientDeviceUuid == peerDeviceA) {
                FscpV2PreKeyLeaseResult.Failed(429, null)
            } else {
                defaultLease(request)
            }
        }
        harness.api.publishedBundleHandler = { _, device ->
            if (device == peerDeviceA) {
                FscpV2PublishedBundleRead.Ok(bundle(peer, peerDeviceA, peerEpoch, peerDeviceAKey))
            } else {
                FscpV2PublishedBundleRead.Failed(404, "not_found")
            }
        }

        val request = plan(harness.planner)

        assertNotNull(request)
        assertTrue(harness.commands.establishRequests.any { it.recipientOneTimePreKeyId == null })
    }

    @Test
    fun `propagates the lease rejection unchanged when the fallback bundle read fails`() = runBlocking {
        val harness = Harness()
        harness.leaseHandler = { request ->
            if (request.recipientDeviceUuid == peerDeviceA) {
                FscpV2PreKeyLeaseResult.Failed(
                    400,
                    "messaging.e2e.devices.prekey_lease_request_invalid",
                )
            } else {
                defaultLease(request)
            }
        }
        harness.api.publishedBundleResult = FscpV2PublishedBundleRead.Failed(404, "not_found")

        val outcome = planOutcome(harness.planner)

        assertEquals(
            FscpSendPlanOutcome.Failed(
                "fscp.v2.rejected",
                "recipient-lease:400:messaging.e2e.devices.prekey_lease_request_invalid",
            ),
            outcome,
        )
        assertTrue(harness.commands.establishRequests.isEmpty())
    }

    @Test
    fun `rejects a fallback bundle that names another device`() = runBlocking {
        val harness = Harness()
        harness.leaseHandler = { request ->
            if (request.recipientDeviceUuid == peerDeviceA) {
                FscpV2PreKeyLeaseResult.Failed(
                    400,
                    "messaging.e2e.devices.prekey_lease_request_invalid",
                )
            } else {
                defaultLease(request)
            }
        }
        harness.api.publishedBundleHandler = { _, _ ->
            FscpV2PublishedBundleRead.Ok(bundle(peer, peerDeviceB, peerEpoch, peerDeviceAKey))
        }

        val outcome = planOutcome(harness.planner)

        assertEquals(FscpSendPlanOutcome.Failed("fscp.v2.bundle", "bundle-device"), outcome)
        assertTrue(harness.commands.establishRequests.isEmpty())
    }

    @Test
    fun `keeps earlier sessions cached when a later establish fails and retries it`() = runBlocking {
        val harness = Harness(
            ownDevices = listOf(FscpV2DeviceRef(localDevice, localDeviceKey)),
        )
        val success = harness.commands.establishHandler
        harness.commands.establishHandler = { request ->
            if (request.recipientOneTimePreKeyId == "opk-$peerDeviceB") {
                FscpOutcome.Unavailable
            } else {
                success(request)
            }
        }

        assertNull(plan(harness.planner))
        assertEquals(2, harness.commands.establishRequests.size)

        harness.commands.establishHandler = success
        val retried = plan(harness.planner)
        assertNotNull(retried)
        assertEquals(3, harness.commands.establishRequests.size)
        assertEquals("opk-$peerDeviceB", harness.commands.establishRequests.last().recipientOneTimePreKeyId)
        assertEquals("session-opk-$peerDeviceA", retried!!.recipients[0].sessionId)
        assertNull(retried.recipients[0].handshake)
        assertNotNull(retried.recipients[1].handshake)
        assertEquals("session-opk-$peerDeviceB", retried.recipients[1].sessionId)
    }

    @Test
    fun `rejects lease failures and suspicious lease answers without establishing`() = runBlocking {
        val leaseFail = Harness()
        leaseFail.leaseHandler = {
            FscpV2PreKeyLeaseResult.Failed(409, "messaging.e2e.pre_keys.exhausted")
        }
        assertNull(plan(leaseFail.planner))
        assertEquals(1, leaseFail.api.leaseRequests.size)
        assertTrue(leaseFail.commands.establishRequests.isEmpty())

        val wrongOwner = Harness()
        wrongOwner.leaseHandler = { request ->
            defaultLease(request).let { leased ->
                val ok = leased as FscpV2PreKeyLeaseResult.Ok
                FscpV2PreKeyLeaseResult.Ok(
                    deviceKeyBundle = bundle(
                        userUuid = peer,
                        deviceUuid = request.recipientDeviceUuid,
                        keyEpochId = peerEpoch,
                        deviceKeyId = request.recipientDeviceKeyId,
                    ),
                    lease = ok.lease,
                )
            }
        }
        assertNull(plan(wrongOwner.planner))
        assertTrue(wrongOwner.commands.establishRequests.isEmpty())

        val foreignReservation = Harness()
        foreignReservation.leaseHandler = { request ->
            defaultLease(request).let { leased ->
                val ok = leased as FscpV2PreKeyLeaseResult.Ok
                FscpV2PreKeyLeaseResult.Ok(ok.deviceKeyBundle, ok.lease.copy(reservedByDeviceUuid = "other-device"))
            }
        }
        assertNull(plan(foreignReservation.planner))
        assertTrue(foreignReservation.commands.establishRequests.isEmpty())

        val expired = Harness()
        expired.leaseHandler = { request ->
            defaultLease(request).let { leased ->
                val ok = leased as FscpV2PreKeyLeaseResult.Ok
                FscpV2PreKeyLeaseResult.Ok(ok.deviceKeyBundle, ok.lease.copy(expiresAt = "2026-12-07T12:00:00.000Z"))
            }
        }
        assertNull(plan(expired.planner))
        assertTrue(expired.commands.establishRequests.isEmpty())
    }

    @Test
    fun `self DM prepares every own device once and mirrors sender and receiver lists`() = runBlocking {
        val harness = Harness()
        val request = plan(harness.planner, recipient = owner)
        assertNotNull(request)
        assertEquals(listOf(owner), harness.api.deviceListRequests)
        assertEquals(
            listOf(localDevice to localDeviceKey, otherDevice to otherDeviceKey),
            harness.api.leaseRequests.map { it.recipientDeviceUuid to it.recipientDeviceKeyId },
        )
        assertTrue(harness.api.leaseRequests.all { it.recipientUserUuid == owner })
        assertEquals(
            listOf("opk-$localDevice", "opk-$otherDevice"),
            harness.commands.establishRequests.map { it.recipientOneTimePreKeyId },
        )
        assertEquals(request!!.senderDevices, request.receiverDevices)
        assertEquals(
            listOf(localDevice to localDeviceKey, otherDevice to otherDeviceKey),
            request.recipients.map { it.deviceUuid to it.recipientDeviceKeyId },
        )
        assertTrue(request.recipients.all { it.userUuid == owner })
    }

    @Test
    fun `deduplicates repeated recipient pairs first-wins before establishing`() = runBlocking {
        val harness = Harness(
            ownDevices = listOf(FscpV2DeviceRef(localDevice, localDeviceKey)),
            peerDevices = listOf(
                FscpV2DeviceRef(peerDeviceA, peerDeviceAKey),
                FscpV2DeviceRef(peerDeviceA, peerDeviceAKey),
                FscpV2DeviceRef(peerDeviceB, peerDeviceBKey),
            ),
        )
        var counter = 0
        harness.leaseHandler = { request ->
            counter += 1
            defaultLease(request).let { leased ->
                val ok = leased as FscpV2PreKeyLeaseResult.Ok
                FscpV2PreKeyLeaseResult.Ok(ok.deviceKeyBundle, ok.lease.copy(preKeyId = "opk-$counter"))
            }
        }

        val request = plan(harness.planner)
        assertNotNull(request)
        assertEquals(3, harness.api.leaseRequests.size)
        assertEquals(2, harness.commands.establishRequests.size)
        assertEquals(
            listOf("opk-1", "opk-3"),
            harness.commands.establishRequests.map { it.recipientOneTimePreKeyId },
        )
        assertEquals(
            listOf(peerDeviceA, peerDeviceB),
            request!!.recipients.map { it.deviceUuid },
        )
    }

    @Test
    fun `refuses unusable own bundle and owner device list before any lease`() = runBlocking {
        val wrongBundle = Harness()
        wrongBundle.commands.bundlesResult = FscpOutcome.Completed(
            fscpV2BundlesDto(active = bundle(owner, otherDevice, ownEpoch, localDeviceKey)),
        )
        assertNull(plan(wrongBundle.planner))
        assertTrue(wrongBundle.api.deviceListRequests.isEmpty())
        assertTrue(wrongBundle.api.leaseRequests.isEmpty())

        val listFailure = Harness()
        listFailure.ownDevicesRead = FscpV2DeviceListRead.Failed(503, "messaging.e2e.devices.unavailable")
        assertNull(plan(listFailure.planner))
        assertTrue(listFailure.api.leaseRequests.isEmpty())
        assertTrue(listFailure.commands.establishRequests.isEmpty())

        val epochMismatch = Harness()
        epochMismatch.ownDevicesRead = FscpV2DeviceListRead.Ok(
            peerEpoch,
            listOf(FscpV2DeviceRef(localDevice, localDeviceKey)),
        )
        assertNull(plan(epochMismatch.planner))
        assertTrue(epochMismatch.api.leaseRequests.isEmpty())

        val missingLocal = Harness(
            ownDevices = listOf(FscpV2DeviceRef(otherDevice, otherDeviceKey)),
        )
        assertNull(plan(missingLocal.planner))
        assertTrue(missingLocal.api.leaseRequests.isEmpty())

        val peerFailure = Harness()
        peerFailure.peerDevicesRead = FscpV2DeviceListRead.Failed(404, "messaging.e2e.users.not_found")
        assertNull(plan(peerFailure.planner))
        assertEquals(listOf(owner, peer), peerFailure.api.deviceListRequests)
        assertTrue(peerFailure.api.leaseRequests.isEmpty())
        assertTrue(peerFailure.commands.establishRequests.isEmpty())
    }

    @Test
    fun `refuses blank params before any host or http call`() = runBlocking {
        val harness = Harness()
        val invalid = listOf(
            mapOf("ownerUserUuid" to "  "),
            mapOf("conversationUuid" to ""),
            mapOf("recipientUserUuid" to " "),
            mapOf("messageUuid" to ""),
            mapOf("messageKeyId" to " "),
            mapOf("clientCreatedAt" to ""),
        )
        for (override in invalid) {
            assertNull(
                plan(
                    harness.planner,
                    recipient = override["recipientUserUuid"] ?: peer,
                    ownerUserUuid = override["ownerUserUuid"] ?: owner,
                    conversationUuid = override["conversationUuid"] ?: conversation,
                    messageUuid = override["messageUuid"] ?: message,
                    messageKeyId = override["messageKeyId"] ?: messageKey,
                    clientCreatedAt = override["clientCreatedAt"] ?: createdAt,
                ),
            )
        }
        val blankDevice = FscpV2SendPlanner(
            commands = harness.commands,
            api = harness.api,
            deviceUuidProvider = { "   " },
            sessionCache = FscpV2SessionCache(),
        )
        assertNull(plan(blankDevice))
        assertTrue(harness.commands.bundlesRequests.isEmpty())
        assertTrue(harness.api.deviceListRequests.isEmpty())
    }

    @Test
    fun `accepts empty text but maps unexpected transport failure to null`() = runBlocking {
        val harness = Harness()
        val request = plan(harness.planner, text = "")
        assertNotNull(request)
        assertEquals("", fscpPreviewText(request!!.plaintext.toString()) ?: "")
        assertFalse(request.plaintext.containsKey("replyTo"))

        val failing = Harness()
        failing.api.deviceListHandler = { throw FscpV2TransportException() }
        assertNull(plan(failing.planner))
    }

    @Test
    fun `resolves the verified device id for its owner and refuses a cleared or foreign binding`() = runBlocking {
        val installDevice = localDevice
        val verifiedDevice = otherDevice
        val ownerDeviceIds = FscpV2OwnerDeviceIds { installDevice }
        ownerDeviceIds.remember(owner, verifiedDevice)

        fun verifiedHarness(provider: (String) -> String): Harness =
            Harness(
                ownDevices = listOf(FscpV2DeviceRef(verifiedDevice, otherDeviceKey)),
                deviceProvider = provider,
            ).apply {
                commands.bundlesResult = FscpOutcome.Completed(
                    fscpV2BundlesDto(active = bundle(owner, verifiedDevice, ownEpoch, otherDeviceKey)),
                )
            }

        // Correct owner: the verified id resolves for this owner and is used over the install id.
        val request = plan(verifiedHarness(ownerDeviceIds::get).planner)
        assertNotNull(request)
        assertEquals(verifiedDevice, request!!.senderDeviceUuid)

        // Cleared binding: get() falls back to the install id, which the bundle does not publish.
        ownerDeviceIds.clear()
        assertNull(plan(verifiedHarness(ownerDeviceIds::get).planner))

        // Verified id bound to another owner: this owner still falls back to the install id.
        val foreignBinding = FscpV2OwnerDeviceIds { installDevice }
        foreignBinding.remember(peer, verifiedDevice)
        assertNull(plan(verifiedHarness(foreignBinding::get).planner))
    }

    @Test
    fun `maps every refusal to a closed failure code without losing the reason`() = runBlocking {
        val wrongBundle = Harness()
        wrongBundle.commands.bundlesResult = FscpOutcome.Completed(
            fscpV2BundlesDto(active = bundle(owner, otherDevice, ownEpoch, localDeviceKey)),
        )
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle"),
            planOutcome(wrongBundle.planner),
        )

        val listFailure = Harness()
        listFailure.ownDevicesRead = FscpV2DeviceListRead.Failed(503, "messaging.e2e.devices.unavailable")
        assertEquals(
            FscpSendPlanOutcome.Failed(
                "fscp.v2.rejected",
                "own-devices:503:messaging.e2e.devices.unavailable",
            ),
            planOutcome(listFailure.planner),
        )

        val epochMismatch = Harness()
        epochMismatch.ownDevicesRead = FscpV2DeviceListRead.Ok(
            peerEpoch,
            listOf(FscpV2DeviceRef(localDevice, localDeviceKey)),
        )
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-epoch"),
            planOutcome(epochMismatch.planner),
        )

        val missingLocal = Harness(
            ownDevices = listOf(FscpV2DeviceRef(otherDevice, otherDeviceKey)),
        )
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-device"),
            planOutcome(missingLocal.planner),
        )

        val peerFailure = Harness()
        peerFailure.peerDevicesRead = FscpV2DeviceListRead.Failed(404, "messaging.e2e.users.not_found")
        assertEquals(
            FscpSendPlanOutcome.Failed(
                "fscp.v2.rejected",
                "recipient-devices:404:messaging.e2e.users.not_found",
            ),
            planOutcome(peerFailure.planner),
        )

        val leaseFail = Harness()
        leaseFail.leaseHandler = {
            FscpV2PreKeyLeaseResult.Failed(409, "messaging.e2e.pre_keys.exhausted")
        }
        assertEquals(
            FscpSendPlanOutcome.Failed(
                "fscp.v2.rejected",
                "recipient-lease:409:messaging.e2e.pre_keys.exhausted",
            ),
            planOutcome(leaseFail.planner),
        )

        val wrongOwner = Harness()
        wrongOwner.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                deviceKeyBundle = bundle(
                    userUuid = owner,
                    deviceUuid = request.recipientDeviceUuid,
                    keyEpochId = peerEpoch,
                    deviceKeyId = request.recipientDeviceKeyId,
                ),
                lease = ok.lease,
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "bundle-owner"),
            planOutcome(wrongOwner.planner),
        )

        val expired = Harness()
        expired.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                ok.deviceKeyBundle,
                ok.lease.copy(expiresAt = "2026-12-07T12:00:00.000Z"),
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "lease-expired"),
            planOutcome(expired.planner),
        )

        val failing = Harness()
        failing.api.deviceListHandler = { throw FscpV2TransportException() }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.transport"),
            planOutcome(failing.planner),
        )

        val establishFail = Harness()
        establishFail.commands.establishHandler = { FscpOutcome.Unavailable }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "establish"),
            planOutcome(establishFail.planner),
        )

        val blank = Harness()
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "params"),
            planOutcome(blank.planner, ownerUserUuid = " "),
        )

        val missingOwnPrimary = Harness()
        missingOwnPrimary.ownDevicesRead = FscpV2DeviceListRead.Ok(
            null,
            listOf(FscpV2DeviceRef(localDevice, localDeviceKey)),
        )
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-devices"),
            planOutcome(missingOwnPrimary.planner),
        )

        val emptyOwnDevices = Harness()
        emptyOwnDevices.ownDevicesRead = FscpV2DeviceListRead.Ok(ownEpoch, emptyList())
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-devices"),
            planOutcome(emptyOwnDevices.planner),
        )

        val ownListNoCode = Harness()
        ownListNoCode.ownDevicesRead = FscpV2DeviceListRead.Failed(503, null)
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.rejected", "own-devices:503"),
            planOutcome(ownListNoCode.planner),
        )

        val noPeerDevices = Harness(peerDevices = emptyList())
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "no-devices"),
            planOutcome(noPeerDevices.planner),
        )

        val blankPeerDevice = Harness(
            peerDevices = listOf(FscpV2DeviceRef(peerDeviceA, " ")),
        )
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "device"),
            planOutcome(blankPeerDevice.planner),
        )

        val foreignLease = Harness()
        foreignLease.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                ok.deviceKeyBundle,
                ok.lease.copy(reservedByDeviceUuid = otherDevice),
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "lease-owner"),
            planOutcome(foreignLease.planner),
        )

        val blankPreKey = Harness()
        blankPreKey.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                ok.deviceKeyBundle,
                ok.lease.copy(preKeyId = " "),
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "pre-key"),
            planOutcome(blankPreKey.planner),
        )

        val wrongBundleDevice = Harness()
        wrongBundleDevice.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                deviceKeyBundle = bundle(
                    userUuid = peer,
                    deviceUuid = peerDeviceB,
                    keyEpochId = peerEpoch,
                    deviceKeyId = request.recipientDeviceKeyId,
                ),
                lease = ok.lease,
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "bundle-device"),
            planOutcome(wrongBundleDevice.planner),
        )

        val wrongBundleDeviceKey = Harness()
        wrongBundleDeviceKey.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                deviceKeyBundle = bundle(
                    userUuid = peer,
                    deviceUuid = request.recipientDeviceUuid,
                    keyEpochId = peerEpoch,
                    deviceKeyId = peerDeviceBKey,
                ),
                lease = ok.lease,
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "bundle-device-key"),
            planOutcome(wrongBundleDeviceKey.planner),
        )

        val wrongBundleEpoch = Harness()
        wrongBundleEpoch.leaseHandler = { request ->
            val ok = defaultLease(request) as FscpV2PreKeyLeaseResult.Ok
            FscpV2PreKeyLeaseResult.Ok(
                deviceKeyBundle = bundle(
                    userUuid = peer,
                    deviceUuid = request.recipientDeviceUuid,
                    keyEpochId = ownEpoch,
                    deviceKeyId = request.recipientDeviceKeyId,
                ),
                lease = ok.lease,
            )
        }
        assertEquals(
            FscpSendPlanOutcome.Failed("fscp.v2.bundle", "bundle-epoch"),
            planOutcome(wrongBundleEpoch.planner),
        )
    }
}
