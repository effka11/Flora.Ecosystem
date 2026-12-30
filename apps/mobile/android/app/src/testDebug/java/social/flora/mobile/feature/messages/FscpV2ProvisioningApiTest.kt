package social.flora.mobile.feature.messages

import java.time.Instant
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeHttpMethod

class FscpV2ProvisioningApiTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val device = "33333333-3333-4333-8333-333333333333"
    private val epoch = "22222222-2222-4222-8222-222222222222"

    private data class Call(
        val method: BridgeHttpMethod,
        val path: String,
        val body: JsonElement?,
    )

    private class FakeTransport : FscpV2Transport {
        val calls = mutableListOf<Call>()
        var handler: suspend (BridgeHttpMethod, String, JsonElement?) -> FscpV2HttpResponse =
            { _, _, _ -> FscpV2HttpResponse(200, null) }

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            calls += Call(method, pathAndQuery, body)
            return handler(method, pathAndQuery, body)
        }
    }

    @Test
    fun `device list parses strict payload and reports error codes`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                200,
                buildJsonObject {
                    put("primaryKeyEpochId", epoch)
                    put("devices", buildJsonArray {
                        add(buildJsonObject {
                            put("deviceUuid", device)
                            put("deviceKeyId", "key-1")
                        })
                    })
                },
            )
        }

        val read = api.deviceList(owner)

        assertEquals(
            FscpV2DeviceListRead.Ok(epoch, listOf(FscpV2DeviceRef(device, "key-1"))),
            read,
        )
        assertEquals("/api/messaging/e2e/users/$owner/devices", transport.calls.single().path)
        assertEquals(BridgeHttpMethod.GET, transport.calls.single().method)

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                200,
                buildJsonObject {
                    put("primaryKeyEpochId", kotlinx.serialization.json.JsonNull)
                    put("devices", buildJsonArray {})
                },
            )
        }
        assertEquals(FscpV2DeviceListRead.Ok(null, emptyList()), api.deviceList(owner))

        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, buildJsonObject { put("devices", buildJsonArray {}) }) }
        assertEquals(
            FscpV2DeviceListRead.Failed(200, "malformed"),
            api.deviceList(owner),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                404,
                buildJsonObject { put("Code", "messaging.users.not_found") },
            )
        }
        assertEquals(
            FscpV2DeviceListRead.Failed(404, "messaging.users.not_found"),
            api.deviceList(owner),
        )
    }

    @Test
    fun `device bundle maps 404 to not found and validates status`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        val bundle = buildJsonObject { put("deviceUuid", device) }

        transport.handler = { _, _, _ -> FscpV2HttpResponse(404, null) }
        assertEquals(FscpV2DeviceBundleRead.NotFound, api.deviceBundle(epoch, device))
        assertEquals(
            "/api/messaging/e2e/epochs/$epoch/devices/$device",
            transport.calls.last().path,
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject {
                put("status", "active")
                put("bundle", bundle)
            })
        }
        assertEquals(
            FscpV2DeviceBundleRead.Found("active", bundle),
            api.deviceBundle(epoch, device),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject {
                put("status", "unknown")
                put("bundle", bundle)
            })
        }
        assertEquals(
            FscpV2DeviceBundleRead.Failed(200, "malformed"),
            api.deviceBundle(epoch, device),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(500, buildJsonObject { put("code", "boom") })
        }
        assertEquals(
            FscpV2DeviceBundleRead.Failed(500, "boom"),
            api.deviceBundle(epoch, device),
        )
    }

    @Test
    fun `published device bundle reads the owner-scoped fallback route`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        val bundle = buildJsonObject { put("deviceUuid", device) }

        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, bundle) }
        assertEquals(FscpV2PublishedBundleRead.Ok(bundle), api.publishedDeviceBundle(owner, device))
        val call = transport.calls.last()
        assertEquals(BridgeHttpMethod.GET, call.method)
        assertEquals("/api/messaging/e2e/users/$owner/devices/$device/bundle", call.path)

        transport.handler = { _, _, _ -> FscpV2HttpResponse(404, buildJsonObject { put("code", "not_found") }) }
        assertEquals(
            FscpV2PublishedBundleRead.Failed(404, "not_found"),
            api.publishedDeviceBundle(owner, device),
        )

        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, null) }
        assertEquals(
            FscpV2PublishedBundleRead.Failed(200, "malformed"),
            api.publishedDeviceBundle(owner, device),
        )
    }

    @Test
    fun `put bundle sends the exact bundle to the bundle route`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        val bundle = fscpV2PendingBundleJson(owner, device, epoch)

        transport.handler = { _, _, _ -> FscpV2HttpResponse(204, null) }
        assertEquals(FscpV2PutResult.Ok, api.putBundle(epoch, device, bundle))
        assertEquals(BridgeHttpMethod.PUT, transport.calls.last().method)
        assertEquals(
            "/api/messaging/e2e/epochs/$epoch/devices/$device/bundle",
            transport.calls.last().path,
        )
        assertEquals(bundle, transport.calls.last().body)

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(409, buildJsonObject { put("code", FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT) })
        }
        assertEquals(
            FscpV2PutResult.Failed(409, FSCP_V2_CODE_BUNDLE_REVISION_CONFLICT),
            api.putBundle(epoch, device, bundle),
        )
    }

    @Test
    fun `recovery envelope parses strict payload and timestamps`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)

        transport.handler = { _, _, _ -> FscpV2HttpResponse(404, null) }
        assertEquals(FscpV2RecoveryEnvelopeRead.NotFound, api.recoveryEnvelope(epoch, device))
        assertEquals(
            "/api/messaging/e2e/epochs/$epoch/devices/$device/recover-key",
            transport.calls.last().path,
        )

        val envelope = buildJsonObject { put("ciphertext", "sealed") }
        val expiresAt = "2026-12-26T12:10:00.500Z"
        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject {
                put("envelope", envelope)
                put("sourceDeviceUuid", "44444444-4444-4444-8444-444444444444")
                put("recoveryRequestId", "recovery-1")
                put("createdAt", "2026-12-26T11:55:00Z")
                put("expiresAt", expiresAt)
                put("trustedDeviceApprovalToken", "ignored")
            })
        }
        val found = api.recoveryEnvelope(epoch, device) as FscpV2RecoveryEnvelopeRead.Found
        assertEquals(envelope, found.envelope)
        assertEquals("recovery-1", found.recoveryRequestId)
        assertEquals("44444444-4444-4444-8444-444444444444", found.sourceDeviceUuid)
        assertEquals(Instant.parse(expiresAt).epochSecond, found.expiresAtUnixSeconds)

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject {
                put("envelope", envelope)
                put("sourceDeviceUuid", "44444444-4444-4444-8444-444444444444")
                put("recoveryRequestId", "recovery-1")
                put("createdAt", "2026-12-26T11:55:00Z")
                put("expiresAt", "not-a-date")
            })
        }
        assertEquals(
            FscpV2RecoveryEnvelopeRead.Failed(200, "malformed"),
            api.recoveryEnvelope(epoch, device),
        )
    }

    @Test
    fun `approval record requires every contract field`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        val full = buildJsonObject {
            put("approvingDeviceUuid", "a")
            put("newDeviceKeyId", "b")
            put("newDeviceSigningEd25519PublicKeyBase64Url", "c")
            put("newDeviceSigningMlDsa65PublicKeyBase64Url", "d")
            put("approvalSignatureBase64Url", "e")
            put("approvalMlDsa65SignatureBase64Url", "f")
            put("approvedAt", "2026-12-26T12:00:00Z")
        }

        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, full) }
        assertEquals(FscpV2ApprovalRead.Ok, api.approvalRecord(device))
        assertEquals("/api/messaging/devices/$device/approve", transport.calls.last().path)

        val missing = buildJsonObject {
            put("approvingDeviceUuid", "a")
            putJsonObject("unused") { put("x", 1) }
        }
        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, missing) }
        assertEquals(
            FscpV2ApprovalRead.Failed(200, "malformed"),
            api.approvalRecord(device),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(404, buildJsonObject { put("code", FSCP_V2_CODE_APPROVAL_NOT_FOUND) })
        }
        assertEquals(
            FscpV2ApprovalRead.Failed(404, FSCP_V2_CODE_APPROVAL_NOT_FOUND),
            api.approvalRecord(device),
        )
    }

    @Test
    fun `require new device approval reads boolean and fails closed on http errors`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject { put("requireNewDeviceApproval", true) })
        }
        assertTrue(api.requireNewDeviceApproval(owner))
        assertEquals("/api/auth/me/security", transport.calls.last().path)

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject { put("RequireNewDeviceApproval", false) })
        }
        assertFalse(api.requireNewDeviceApproval(owner))

        transport.handler = { _, _, _ -> FscpV2HttpResponse(200, buildJsonObject {}) }
        assertFalse(api.requireNewDeviceApproval(owner))

        transport.handler = { _, _, _ -> FscpV2HttpResponse(503, null) }
        assertTrue(api.requireNewDeviceApproval(owner))
    }

    @Test
    fun `pre key lease posts the exact body and parses bundle and descriptor`() = runBlocking {
        val transport = FakeTransport()
        val api = FscpV2HttpApi(transport)
        val recipient = "55555555-5555-4555-8555-555555555555"
        val recipientDevice = "66666666-6666-4666-8666-666666666666"
        val bundle = buildJsonObject { put("deviceUuid", recipientDevice) }
        val request = FscpV2PreKeyLeaseRequest(
            keyEpochId = " $epoch ",
            deviceUuid = " $device ",
            recipientUserUuid = recipient,
            recipientDeviceUuid = recipientDevice,
            recipientDeviceKeyId = "key-1",
            idempotencyKey = "idem-1",
        )
        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                200,
                buildJsonObject {
                    put("deviceKeyBundle", bundle)
                    putJsonObject("lease") {
                        put("leaseId", "lease-1")
                        put("reservedByDeviceUuid", device)
                        put("expiresAt", "2026-12-26T12:00:00.000Z")
                        put("preKeyId", "opk-1")
                    }
                },
            )
        }

        assertEquals(
            FscpV2PreKeyLeaseResult.Ok(
                deviceKeyBundle = bundle,
                lease = FscpV2PreKeyLeaseDescriptor(
                    leaseId = "lease-1",
                    reservedByDeviceUuid = device,
                    expiresAt = "2026-12-26T12:00:00.000Z",
                    preKeyId = "opk-1",
                ),
            ),
            api.leasePreKey(request),
        )
        val call = transport.calls.last()
        assertEquals(BridgeHttpMethod.POST, call.method)
        assertEquals("/api/messaging/e2e/epochs/$epoch/devices/$device/pre-key", call.path)
        assertEquals(
            buildJsonObject {
                put("recipientUserUuid", recipient)
                put("recipientDeviceUuid", recipientDevice)
                put("recipientDeviceKeyId", "key-1")
                put("idempotencyKey", "idem-1")
            },
            call.body,
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                409,
                buildJsonObject { put("code", "messaging.e2e.pre_keys.exhausted") },
            )
        }
        assertEquals(
            FscpV2PreKeyLeaseResult.Failed(409, "messaging.e2e.pre_keys.exhausted"),
            api.leasePreKey(request),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(200, buildJsonObject { put("deviceKeyBundle", bundle) })
        }
        assertEquals(
            FscpV2PreKeyLeaseResult.Failed(200, "malformed"),
            api.leasePreKey(request),
        )

        transport.handler = { _, _, _ ->
            FscpV2HttpResponse(
                200,
                buildJsonObject {
                    put("deviceKeyBundle", bundle)
                    putJsonObject("lease") {
                        put("leaseId", "lease-1")
                        put("reservedByDeviceUuid", device)
                        put("expiresAt", "2026-12-26T12:00:00.000Z")
                        put("preKeyId", "   ")
                    }
                },
            )
        }
        assertEquals(
            FscpV2PreKeyLeaseResult.Failed(200, "malformed"),
            api.leasePreKey(request),
        )
    }

    @Test
    fun `iso utc parser accepts Z and explicit offsets`() {
        val z = parseFscpV2IsoUtcMillis("2026-12-26T12:00:00.250Z")
        val offset = parseFscpV2IsoUtcMillis("2026-12-26T15:00:00.250+03:00")
        assertEquals(Instant.parse("2026-12-26T12:00:00.250Z").toEpochMilli(), z)
        assertEquals(z, offset)
        assertEquals(null, parseFscpV2IsoUtcMillis(""))
        assertEquals(null, parseFscpV2IsoUtcMillis("2026-12-26 12:00:00"))
    }
}
