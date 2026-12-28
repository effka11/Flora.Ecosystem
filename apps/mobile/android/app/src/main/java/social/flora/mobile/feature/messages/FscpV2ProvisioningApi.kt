package social.flora.mobile.feature.messages

import java.text.ParsePosition
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put
import social.flora.ffi.ApiResult
import social.flora.ffi.FloraApiClient
import social.flora.ffi.contracts.BridgeHttpMethod

/** Transport failure of the authenticated API proxy (`ApiResult.Failure`). */
internal class FscpV2TransportException : Exception()

/** HTTP-shaped response of the v2 provisioning adapters: status plus the parsed JSON body. */
internal data class FscpV2HttpResponse(
    val status: Int,
    val body: JsonElement?,
)

/** HTTP seam of the v2 provisioning adapters; production wraps [FloraApiClient]. */
internal fun interface FscpV2Transport {
    /** Performs one authenticated request; throws [FscpV2TransportException] on transport failure. */
    suspend fun request(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement?,
    ): FscpV2HttpResponse
}

internal class FscpV2ApiTransport(private val api: FloraApiClient) : FscpV2Transport {
    override suspend fun request(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement?,
    ): FscpV2HttpResponse = when (val result = api.request(method, pathAndQuery, body)) {
        is ApiResult.Response -> FscpV2HttpResponse(result.status, result.body)
        is ApiResult.Failure -> throw FscpV2TransportException()
    }
}

internal data class FscpV2DeviceRef(
    val deviceUuid: String,
    val deviceKeyId: String,
)

/** Owner-scoped device list read (`GET /api/messaging/e2e/users/{owner}/devices`). */
internal sealed interface FscpV2DeviceListRead {
    data class Ok(
        val primaryKeyEpochId: String?,
        val devices: List<FscpV2DeviceRef>,
    ) : FscpV2DeviceListRead

    data class Failed(val status: Int, val code: String?) : FscpV2DeviceListRead
}

/** Published active bundle of one device in its owner's primary epoch (signed-pre-key fallback). */
internal sealed interface FscpV2PublishedBundleRead {
    data class Ok(val bundle: JsonObject) : FscpV2PublishedBundleRead

    data class Failed(val status: Int, val code: String?) : FscpV2PublishedBundleRead
}

/** One published device bundle read (`GET /api/messaging/e2e/epochs/{epoch}/devices/{device}`). */
internal sealed interface FscpV2DeviceBundleRead {
    data object NotFound : FscpV2DeviceBundleRead

    data class Found(val status: String, val bundle: JsonObject) : FscpV2DeviceBundleRead

    data class Failed(val status: Int, val code: String?) : FscpV2DeviceBundleRead
}

/** Bundle publish result (`PUT /api/messaging/e2e/epochs/{epoch}/devices/{device}/bundle`). */
internal sealed interface FscpV2PutResult {
    data object Ok : FscpV2PutResult

    data class Failed(val status: Int, val code: String?) : FscpV2PutResult
}

/** Stored D2D recovery envelope read (`GET .../devices/{device}/recover-key`). */
internal sealed interface FscpV2RecoveryEnvelopeRead {
    data object NotFound : FscpV2RecoveryEnvelopeRead

    data class Found(
        val envelope: JsonObject,
        val sourceDeviceUuid: String,
        val recoveryRequestId: String,
        val createdAt: String,
        val expiresAt: String,
        val expiresAtUnixSeconds: Long,
    ) : FscpV2RecoveryEnvelopeRead

    data class Failed(val status: Int, val code: String?) : FscpV2RecoveryEnvelopeRead
}

/** Owner-scoped approval record read (`GET /api/messaging/devices/{device}/approve`). */
internal sealed interface FscpV2ApprovalRead {
    data object Ok : FscpV2ApprovalRead

    data class Failed(val status: Int, val code: String?) : FscpV2ApprovalRead
}

/** HTTP ports of the v2 provisioning choreographer (mirror of RN `v2_*_api.ts`). */
internal interface FscpV2Api {
    suspend fun deviceList(ownerUserUuid: String): FscpV2DeviceListRead

    suspend fun deviceBundle(keyEpochId: String, deviceUuid: String): FscpV2DeviceBundleRead

    suspend fun publishedDeviceBundle(
        userUuid: String,
        deviceUuid: String,
    ): FscpV2PublishedBundleRead

    suspend fun putBundle(
        keyEpochId: String,
        deviceUuid: String,
        bundle: JsonObject,
    ): FscpV2PutResult

    suspend fun recoveryEnvelope(
        keyEpochId: String,
        deviceUuid: String,
    ): FscpV2RecoveryEnvelopeRead

    suspend fun approvalRecord(deviceUuid: String): FscpV2ApprovalRead

    suspend fun requireNewDeviceApproval(ownerUserUuid: String): Boolean

    suspend fun leasePreKey(request: FscpV2PreKeyLeaseRequest): FscpV2PreKeyLeaseResult
}

/**
 * Host-side HTTP adapters of the v2 enrollment, recovery, approval and activation ports.
 *
 * Every 2xx body is parsed strictly exactly like the RN adapters; a malformed body becomes
 * `code: "malformed"` instead of throwing, a non-2xx response carries the server error code and
 * only a transport failure propagates (as [FscpV2TransportException]).
 */
internal class FscpV2HttpApi(
    private val transport: FscpV2Transport,
) : FscpV2Api {
    override suspend fun deviceList(ownerUserUuid: String): FscpV2DeviceListRead {
        val path = "/api/messaging/e2e/users/${encodeMessagesSegment(ownerUserUuid)}/devices"
        val response = transport.request(BridgeHttpMethod.GET, path, null)
        if (response.status !in 200..299) {
            return FscpV2DeviceListRead.Failed(response.status, readErrorCode(response.body))
        }
        val body = response.body as? JsonObject
            ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val primary = body["primaryKeyEpochId"]
            ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val primaryKeyEpochId: String? = when {
            primary is JsonNull -> null
            primary is JsonPrimitive && primary.isString && primary.content.trim().isNotEmpty() ->
                primary.content
            else -> return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        }
        val devices = body["devices"] as? JsonArray
            ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val parsed = ArrayList<FscpV2DeviceRef>(devices.size)
        for (entry in devices) {
            val obj = entry as? JsonObject
                ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
            val deviceUuid = obj.nonBlankString("deviceUuid")
                ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
            val deviceKeyId = obj.nonBlankString("deviceKeyId")
                ?: return FscpV2DeviceListRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
            parsed += FscpV2DeviceRef(deviceUuid = deviceUuid, deviceKeyId = deviceKeyId)
        }
        return FscpV2DeviceListRead.Ok(
            primaryKeyEpochId = primaryKeyEpochId,
            devices = parsed,
        )
    }

    override suspend fun deviceBundle(
        keyEpochId: String,
        deviceUuid: String,
    ): FscpV2DeviceBundleRead {
        val path = "/api/messaging/e2e/epochs/${encodeMessagesSegment(keyEpochId)}" +
            "/devices/${encodeMessagesSegment(deviceUuid)}"
        val response = transport.request(BridgeHttpMethod.GET, path, null)
        if (response.status == 404) return FscpV2DeviceBundleRead.NotFound
        if (response.status !in 200..299) {
            return FscpV2DeviceBundleRead.Failed(response.status, readErrorCode(response.body))
        }
        val body = response.body as? JsonObject
            ?: return FscpV2DeviceBundleRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val status = body.nonBlankString("status")
        val bundle = body["bundle"] as? JsonObject
        if (status == null || status !in FSCP_V2_DEVICE_STATUSES || bundle == null) {
            return FscpV2DeviceBundleRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        }
        return FscpV2DeviceBundleRead.Found(status = status, bundle = bundle)
    }

    override suspend fun publishedDeviceBundle(
        userUuid: String,
        deviceUuid: String,
    ): FscpV2PublishedBundleRead {
        val path = "/api/messaging/e2e/users/${encodeMessagesSegment(userUuid)}" +
            "/devices/${encodeMessagesSegment(deviceUuid)}/bundle"
        val response = transport.request(BridgeHttpMethod.GET, path, null)
        if (response.status !in 200..299) {
            return FscpV2PublishedBundleRead.Failed(response.status, readErrorCode(response.body))
        }
        val body = response.body as? JsonObject
            ?: return FscpV2PublishedBundleRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        return FscpV2PublishedBundleRead.Ok(body)
    }

    override suspend fun putBundle(
        keyEpochId: String,
        deviceUuid: String,
        bundle: JsonObject,
    ): FscpV2PutResult {
        val path = "/api/messaging/e2e/epochs/${encodeMessagesSegment(keyEpochId)}" +
            "/devices/${encodeMessagesSegment(deviceUuid)}/bundle"
        val response = transport.request(BridgeHttpMethod.PUT, path, bundle)
        if (response.status in 200..299) return FscpV2PutResult.Ok
        return FscpV2PutResult.Failed(response.status, readErrorCode(response.body))
    }

    override suspend fun recoveryEnvelope(
        keyEpochId: String,
        deviceUuid: String,
    ): FscpV2RecoveryEnvelopeRead {
        val path = "/api/messaging/e2e/epochs/${encodeMessagesSegment(keyEpochId)}" +
            "/devices/${encodeMessagesSegment(deviceUuid)}/recover-key"
        val response = transport.request(BridgeHttpMethod.GET, path, null)
        if (response.status == 404) return FscpV2RecoveryEnvelopeRead.NotFound
        if (response.status !in 200..299) {
            return FscpV2RecoveryEnvelopeRead.Failed(response.status, readErrorCode(response.body))
        }
        val body = response.body as? JsonObject
            ?: return FscpV2RecoveryEnvelopeRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val envelope = body["envelope"] as? JsonObject
        val sourceDeviceUuid = body.nonBlankString("sourceDeviceUuid")
        val recoveryRequestId = body.nonBlankString("recoveryRequestId")
        val createdAt = body.nonBlankString("createdAt")
        val expiresAt = body.nonBlankString("expiresAt")
        val expiresAtMs = expiresAt?.let(::parseFscpV2IsoUtcMillis)
        if (envelope == null || sourceDeviceUuid == null || recoveryRequestId == null ||
            createdAt == null || expiresAt == null || expiresAtMs == null
        ) {
            return FscpV2RecoveryEnvelopeRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        }
        return FscpV2RecoveryEnvelopeRead.Found(
            envelope = envelope,
            sourceDeviceUuid = sourceDeviceUuid,
            recoveryRequestId = recoveryRequestId,
            createdAt = createdAt,
            expiresAt = expiresAt,
            expiresAtUnixSeconds = expiresAtMs / 1000L,
        )
    }

    override suspend fun approvalRecord(deviceUuid: String): FscpV2ApprovalRead {
        val path = "/api/messaging/devices/${encodeMessagesSegment(deviceUuid)}/approve"
        val response = transport.request(BridgeHttpMethod.GET, path, null)
        if (response.status !in 200..299) {
            return FscpV2ApprovalRead.Failed(response.status, readErrorCode(response.body))
        }
        val body = response.body as? JsonObject
            ?: return FscpV2ApprovalRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        if (FSCP_V2_APPROVAL_FIELDS.any { body.nonBlankString(it) == null }) {
            return FscpV2ApprovalRead.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        }
        return FscpV2ApprovalRead.Ok
    }

    override suspend fun requireNewDeviceApproval(ownerUserUuid: String): Boolean {
        val response = transport.request(BridgeHttpMethod.GET, "/api/auth/me/security", null)
        // RN `authGetJson` rejects on non-2xx and provisioning treats any failure as
        // "approval required"; a 2xx body without the flag reads as false (`readBool`).
        if (response.status !in 200..299) return true
        val body = response.body as? JsonObject ?: return false
        return body.booleanField("requireNewDeviceApproval")
            ?: body.booleanField("RequireNewDeviceApproval")
            ?: false
    }

    override suspend fun leasePreKey(request: FscpV2PreKeyLeaseRequest): FscpV2PreKeyLeaseResult {
        val path = "/api/messaging/e2e/epochs/${encodeMessagesSegment(request.keyEpochId.trim())}" +
            "/devices/${encodeMessagesSegment(request.deviceUuid.trim())}/pre-key"
        val body = buildJsonObject {
            put("recipientUserUuid", request.recipientUserUuid)
            put("recipientDeviceUuid", request.recipientDeviceUuid)
            put("recipientDeviceKeyId", request.recipientDeviceKeyId)
            put("idempotencyKey", request.idempotencyKey)
        }
        val response = transport.request(BridgeHttpMethod.POST, path, body)
        if (response.status !in 200..299) {
            return FscpV2PreKeyLeaseResult.Failed(response.status, readErrorCode(response.body))
        }
        val payload = response.body as? JsonObject
            ?: return FscpV2PreKeyLeaseResult.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val bundle = payload["deviceKeyBundle"] as? JsonObject
            ?: return FscpV2PreKeyLeaseResult.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val lease = payload["lease"] as? JsonObject
            ?: return FscpV2PreKeyLeaseResult.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        val leaseId = lease.nonBlankString("leaseId")
        val reservedBy = lease.nonBlankString("reservedByDeviceUuid")
        val expiresAt = lease.nonBlankString("expiresAt")
        val preKeyId = lease.nonBlankString("preKeyId")
        if (leaseId == null || reservedBy == null || expiresAt == null || preKeyId == null) {
            return FscpV2PreKeyLeaseResult.Failed(response.status, FSCP_V2_PARSE_MALFORMED)
        }
        return FscpV2PreKeyLeaseResult.Ok(
            deviceKeyBundle = bundle,
            lease = FscpV2PreKeyLeaseDescriptor(
                leaseId = leaseId,
                reservedByDeviceUuid = reservedBy,
                expiresAt = expiresAt,
                preKeyId = preKeyId,
            ),
        )
    }

    companion object {
        private val FSCP_V2_DEVICE_STATUSES = setOf("pending", "active", "revoked")

        private val FSCP_V2_APPROVAL_FIELDS = listOf(
            "approvingDeviceUuid",
            "newDeviceKeyId",
            "newDeviceSigningEd25519PublicKeyBase64Url",
            "newDeviceSigningMlDsa65PublicKeyBase64Url",
            "approvalSignatureBase64Url",
            "approvalMlDsa65SignatureBase64Url",
            "approvedAt",
        )
    }
}

internal const val FSCP_V2_PARSE_MALFORMED: String = "malformed"

/** First `bundleRevision` of a §3.2 device bundle; the server stores revisions strictly upward. */
internal const val FSCP_V2_BUNDLE_REVISION: Int = 1

private fun readErrorCode(body: JsonElement?): String? {
    val obj = body as? JsonObject ?: return null
    return obj.stringField("code") ?: obj.stringField("Code")
}

internal fun JsonObject.stringField(name: String): String? =
    (this[name] as? JsonPrimitive)?.takeIf { it.isString }?.content

internal fun JsonObject.nonBlankString(name: String): String? =
    stringField(name)?.takeIf { it.trim().isNotEmpty() }

private fun JsonObject.booleanField(name: String): Boolean? {
    val primitive = this[name] as? JsonPrimitive ?: return null
    if (primitive is JsonNull || primitive.isString) return null
    return primitive.booleanOrNull
}

/** JSON number as an integer field; `null` for strings, booleans and fractional numbers. */
internal fun JsonObject.intField(name: String): Int? {
    val primitive = this[name] as? JsonPrimitive ?: return null
    if (primitive is JsonNull || primitive.isString) return null
    return primitive.intOrNull
}

/** ISO-8601 UTC instant from `nowIso` (RN `new Date().toISOString()`). */
private val ISO_UTC_FORMAT_PATTERNS = listOf(
    "yyyy-MM-dd'T'HH:mm:ss.SSSXXX",
    "yyyy-MM-dd'T'HH:mm:ssXXX",
)

internal fun fscpV2NowIso(): String {
    val format = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.US)
    format.timeZone = TimeZone.getTimeZone("UTC")
    return format.format(Date())
}

/** Parses an ISO-8601 timestamp with `Z` or an explicit offset; `null` when unparseable. */
internal fun parseFscpV2IsoUtcMillis(value: String): Long? {
    val trimmed = value.trim()
    if (trimmed.isEmpty()) return null
    for (pattern in ISO_UTC_FORMAT_PATTERNS) {
        val format = SimpleDateFormat(pattern, Locale.US).apply {
            isLenient = false
            timeZone = TimeZone.getTimeZone("UTC")
        }
        val position = ParsePosition(0)
        val parsed = format.parse(trimmed, position) ?: continue
        if (position.index == trimmed.length) return parsed.time
    }
    return null
}
