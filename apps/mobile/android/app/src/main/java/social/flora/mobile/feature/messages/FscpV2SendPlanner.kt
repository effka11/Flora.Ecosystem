package social.flora.mobile.feature.messages

import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import social.flora.ffi.FscpOutcome
import social.flora.ffi.contracts.FscpV2DeviceBundlesDto
import social.flora.ffi.contracts.FscpV2DeviceBundlesRequest
import social.flora.ffi.contracts.FscpV2DeviceRefDto
import social.flora.ffi.contracts.FscpV2EstablishOutboundRequest
import social.flora.ffi.contracts.FscpV2SendDmRequest
import social.flora.ffi.contracts.FscpV2SendRecipientDto
import social.flora.ffi.contracts.FscpV2SessionDto

/** One device of a recipient primary epoch (`FscpV2RecipientDeviceRef`). */
internal data class FscpV2RecipientDeviceRef(
    val deviceUuid: String,
    val deviceKeyId: String,
)

/** Recipient device-list read of the send path (`FscpV2RecipientDevices`). */
internal sealed interface FscpV2RecipientDevices {
    data class Ok(
        val primaryKeyEpochId: String?,
        val devices: List<FscpV2RecipientDeviceRef>,
    ) : FscpV2RecipientDevices

    data class Failed(val status: Int, val code: String?) : FscpV2RecipientDevices
}

/** One-time pre-key lease request; path ids and body ids mirror RN `V2PreKeyLeaseRequest`. */
internal data class FscpV2PreKeyLeaseRequest(
    val keyEpochId: String,
    val deviceUuid: String,
    val recipientUserUuid: String,
    val recipientDeviceUuid: String,
    val recipientDeviceKeyId: String,
    val idempotencyKey: String,
)

/** Server-side lease descriptor (`PreKeyLeaseDescriptorV2Dto`). */
internal data class FscpV2PreKeyLeaseDescriptor(
    val leaseId: String,
    val reservedByDeviceUuid: String,
    val expiresAt: String,
    val preKeyId: String,
)

/** Verified lease answer: the recipient bundle and the descriptor that owns it. */
internal sealed interface FscpV2PreKeyLeaseResult {
    data class Ok(
        val deviceKeyBundle: JsonObject,
        val lease: FscpV2PreKeyLeaseDescriptor,
    ) : FscpV2PreKeyLeaseResult

    data class Failed(val status: Int, val code: String?) : FscpV2PreKeyLeaseResult
}

/** HTTP ports of the recipient preparer (`FscpV2RecipientsApi`). */
internal interface FscpV2RecipientsApi {
    suspend fun getUserDevices(userUuid: String): FscpV2RecipientDevices

    suspend fun leasePreKey(request: FscpV2PreKeyLeaseRequest): FscpV2PreKeyLeaseResult

    suspend fun publishedDeviceBundle(
        userUuid: String,
        deviceUuid: String,
    ): FscpV2PublishedBundleRead
}

/** Verified recipient plan passed to `fscp.v2.establishOutbound` / `fscp.v2.sendDm`. */
internal data class FscpV2HostRecipientPlan(
    val userUuid: String,
    val deviceUuid: String,
    val deviceKeyId: String,
    val bundleJson: String,
    val oneTimePreKeyId: String?,
)

internal enum class FscpV2RecipientsStage { DEVICES, LEASE }

internal enum class FscpV2RecipientsBundleReason {
    PARAMS,
    NO_DEVICES,
    DEVICE,
    LEASE_OWNER,
    LEASE_EXPIRED,
    PRE_KEY,
    BUNDLE_OWNER,
    BUNDLE_DEVICE,
    BUNDLE_DEVICE_KEY,
    BUNDLE_EPOCH,
}

internal sealed interface FscpV2RecipientsOutcome {
    data class Prepared(
        val plans: List<FscpV2HostRecipientPlan>,
        val receiverDevices: List<FscpV2DeviceRefDto>,
        val keyEpochId: String,
    ) : FscpV2RecipientsOutcome

    data class Rejected(
        val stage: FscpV2RecipientsStage,
        val status: Int,
        val code: String?,
    ) : FscpV2RecipientsOutcome

    data class Bundle(val reason: FscpV2RecipientsBundleReason) : FscpV2RecipientsOutcome
}

/**
 * Kotlin port of `createFscpV2SendRecipients` (`v2_send_recipients.ts`).
 *
 * Reads the recipient device list, leases exactly one one-time pre-key per device in list order
 * and verifies the leased bundle against the request before returning plans. A single failed
 * lease or trust check aborts the whole batch so the host never mixes issuances.
 */
internal class FscpV2SendRecipients(private val api: FscpV2RecipientsApi) {
    suspend fun prepare(
        recipientUserUuid: String,
        senderUserUuid: String,
        senderDeviceUuid: String,
        senderKeyEpochId: String,
        newIdempotencyKey: () -> String,
        hasEstablishedSession: (String) -> Boolean = { false },
        nowMillis: () -> Long = { System.currentTimeMillis() },
    ): FscpV2RecipientsOutcome {
        if (!recipientUserUuid.hasFscpV2Text() || !senderUserUuid.hasFscpV2Text() ||
            !senderDeviceUuid.hasFscpV2Text() || !senderKeyEpochId.hasFscpV2Text()
        ) {
            return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.PARAMS)
        }
        val recipient = normalizeFscpV2Id(recipientUserUuid)
        val senderDevice = normalizeFscpV2Id(senderDeviceUuid)
        val senderEpoch = normalizeFscpV2Id(senderKeyEpochId)

        val devicesRead = api.getUserDevices(recipient)
        if (devicesRead is FscpV2RecipientDevices.Failed) {
            return FscpV2RecipientsOutcome.Rejected(
                stage = FscpV2RecipientsStage.DEVICES,
                status = devicesRead.status,
                code = devicesRead.code,
            )
        }
        val devices = devicesRead as FscpV2RecipientDevices.Ok
        val primary = devices.primaryKeyEpochId
        if (primary == null || !primary.hasFscpV2Text() || devices.devices.isEmpty()) {
            return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.NO_DEVICES)
        }
        val keyEpochId = normalizeFscpV2Id(primary)

        // Validate the whole list before the first lease so a malformed entry later in the
        // list cannot burn one-time pre-keys on the entries before it.
        val verifiedDevices = ArrayList<FscpV2RecipientDeviceRef>(devices.devices.size)
        for (device in devices.devices) {
            if (!device.deviceUuid.hasFscpV2Text() || !device.deviceKeyId.hasFscpV2Text()) {
                return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.DEVICE)
            }
            verifiedDevices += FscpV2RecipientDeviceRef(
                deviceUuid = normalizeFscpV2Id(device.deviceUuid),
                deviceKeyId = normalizeFscpV2Id(device.deviceKeyId),
            )
        }

        val plans = ArrayList<FscpV2HostRecipientPlan>(verifiedDevices.size)
        val receiverDevices = ArrayList<FscpV2DeviceRefDto>(verifiedDevices.size)
        for (device in verifiedDevices) {
            val deviceUuid = device.deviceUuid
            val deviceKeyId = device.deviceKeyId
            receiverDevices += FscpV2DeviceRefDto(
                userUuid = recipient,
                deviceUuid = deviceUuid,
                deviceKeyId = deviceKeyId,
            )
            // A device with an established directed session is not leased: its send carries no
            // handshake, so leasing would only burn the recipient's one-time pre-key pool.
            if (hasEstablishedSession(deviceKeyId)) {
                plans += FscpV2HostRecipientPlan(
                    userUuid = recipient,
                    deviceUuid = deviceUuid,
                    deviceKeyId = deviceKeyId,
                    bundleJson = "{}",
                    oneTimePreKeyId = null,
                )
                continue
            }
            val leased = api.leasePreKey(
                FscpV2PreKeyLeaseRequest(
                    keyEpochId = senderEpoch,
                    deviceUuid = senderDevice,
                    recipientUserUuid = recipient,
                    recipientDeviceUuid = deviceUuid,
                    recipientDeviceKeyId = deviceKeyId,
                    idempotencyKey = newIdempotencyKey(),
                ),
            )
            if (leased is FscpV2PreKeyLeaseResult.Failed) {
                if (!fscpPreKeyLeaseDenied(leased.status, leased.code)) {
                    return FscpV2RecipientsOutcome.Rejected(
                        stage = FscpV2RecipientsStage.LEASE,
                        status = leased.status,
                        code = leased.code,
                    )
                }
                // Exhausted pool or rate limit: read the published active bundle once and fall
                // back to its signed pre-key (`oneTimePreKeyId = null`).
                val fallback = api.publishedDeviceBundle(recipient, deviceUuid)
                if (fallback !is FscpV2PublishedBundleRead.Ok) {
                    return FscpV2RecipientsOutcome.Rejected(
                        stage = FscpV2RecipientsStage.LEASE,
                        status = leased.status,
                        code = leased.code,
                    )
                }
                fscpVerifyBundleIdentity(
                    bundle = fallback.bundle,
                    recipient = recipient,
                    deviceUuid = deviceUuid,
                    deviceKeyId = deviceKeyId,
                    keyEpochId = keyEpochId,
                )?.let { return FscpV2RecipientsOutcome.Bundle(it) }
                plans += FscpV2HostRecipientPlan(
                    userUuid = recipient,
                    deviceUuid = deviceUuid,
                    deviceKeyId = deviceKeyId,
                    bundleJson = Json.encodeToString(JsonElement.serializer(), fallback.bundle),
                    oneTimePreKeyId = null,
                )
                continue
            }
            val ok = leased as FscpV2PreKeyLeaseResult.Ok
            val lease = ok.lease
            if (normalizeFscpV2Id(lease.reservedByDeviceUuid) != senderDevice) {
                return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.LEASE_OWNER)
            }
            val expiresAtMs = parseFscpV2IsoUtcMillis(lease.expiresAt)
            if (expiresAtMs == null || expiresAtMs <= nowMillis()) {
                return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.LEASE_EXPIRED)
            }
            if (!lease.preKeyId.hasFscpV2Text()) {
                return FscpV2RecipientsOutcome.Bundle(FscpV2RecipientsBundleReason.PRE_KEY)
            }
            val bundle = ok.deviceKeyBundle
            fscpVerifyBundleIdentity(
                bundle = bundle,
                recipient = recipient,
                deviceUuid = deviceUuid,
                deviceKeyId = deviceKeyId,
                keyEpochId = keyEpochId,
            )?.let { return FscpV2RecipientsOutcome.Bundle(it) }
            plans += FscpV2HostRecipientPlan(
                userUuid = recipient,
                deviceUuid = deviceUuid,
                deviceKeyId = deviceKeyId,
                bundleJson = Json.encodeToString(JsonElement.serializer(), bundle),
                oneTimePreKeyId = lease.preKeyId,
            )
        }
        return FscpV2RecipientsOutcome.Prepared(
            plans = plans,
            receiverDevices = receiverDevices,
            keyEpochId = keyEpochId,
        )
    }
}

/** Process-local directed-session cache keyed by normalized owner + recipient `deviceKeyId`. */
internal class FscpV2SessionCache {
    private val sessions = ConcurrentHashMap<String, String>()

    fun get(key: String): String? = sessions[key]

    fun put(key: String, sessionId: String) {
        sessions[key] = sessionId
    }

    fun clear() {
        sessions.clear()
    }

    companion object {
        /** Shared like the RN module-level v2 host instance. */
        val shared: FscpV2SessionCache = FscpV2SessionCache()
    }
}

/** Narrow command seam of the send path (`deviceBundles` + `establishOutbound`). */
internal interface FscpV2SendCommands {
    suspend fun deviceBundles(request: FscpV2DeviceBundlesRequest): FscpOutcome<FscpV2DeviceBundlesDto>

    suspend fun establishOutbound(
        request: FscpV2EstablishOutboundRequest,
    ): FscpOutcome<FscpV2SessionDto>
}

/**
 * Kotlin port of the v2 text-send composition (`v2_send_text.ts` + `v2_host.ts` send path).
 *
 * Reads the local active bundle, validates the local device against the owner device list,
 * prepares verified recipient plans (including the other-own-device self-copy), resolves directed
 * sessions through [FscpV2SessionCache] and builds the `fscp.v2.sendDm` request. Any failure maps
 * to a closed [FscpSendPlanOutcome.Failed] code with its reason, so the controller reports a
 * clean failed/retry state instead of throwing.
 */
internal class FscpV2SendPlanner(
    private val commands: FscpV2SendCommands,
    private val api: FscpV2Api,
    private val deviceUuidProvider: (String) -> String,
    private val newIdempotencyKey: () -> String = { UUID.randomUUID().toString() },
    private val nowMillis: () -> Long = { System.currentTimeMillis() },
    private val sessionCache: FscpV2SessionCache = FscpV2SessionCache.shared,
) : FscpSendRequestPlanner {
    override suspend fun plan(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        text: String,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome = planSafely(
        ownerUserUuid = ownerUserUuid,
        conversationUuid = conversationUuid,
        recipientUserUuid = recipientUserUuid,
        plaintext = fscpTextPlaintextJson(text, clientCreatedAt),
        messageUuid = messageUuid,
        messageKeyId = messageKeyId,
        clientCreatedAt = clientCreatedAt,
    )

    override suspend fun planPlaintext(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        plaintext: JsonObject,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome = planSafely(
        ownerUserUuid = ownerUserUuid,
        conversationUuid = conversationUuid,
        recipientUserUuid = recipientUserUuid,
        plaintext = plaintext,
        messageUuid = messageUuid,
        messageKeyId = messageKeyId,
        clientCreatedAt = clientCreatedAt,
    )

    private suspend fun planSafely(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        plaintext: JsonObject,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome = try {
        planOrOutcome(
            ownerUserUuid = ownerUserUuid,
            conversationUuid = conversationUuid,
            recipientUserUuid = recipientUserUuid,
            plaintext = plaintext,
            messageUuid = messageUuid,
            messageKeyId = messageKeyId,
            clientCreatedAt = clientCreatedAt,
        )
    } catch (cancellation: CancellationException) {
        throw cancellation
    } catch (_: Exception) {
        FscpSendPlanOutcome.Failed("fscp.v2.transport")
    }

    private suspend fun planOrOutcome(
        ownerUserUuid: String,
        conversationUuid: String,
        recipientUserUuid: String,
        plaintext: JsonObject,
        messageUuid: String,
        messageKeyId: String,
        clientCreatedAt: String,
    ): FscpSendPlanOutcome {
        if (!ownerUserUuid.hasFscpV2Text() || !conversationUuid.hasFscpV2Text() ||
            !recipientUserUuid.hasFscpV2Text() ||
            !messageUuid.hasFscpV2Text() || !messageKeyId.hasFscpV2Text() ||
            !clientCreatedAt.hasFscpV2Text()
        ) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "params")
        }
        val owner = normalizeFscpV2Id(ownerUserUuid)
        // The sender device resolves per owner so a restored installation sends with the id
        // verified for that owner rather than the freshly minted install id.
        val senderDeviceRaw = runCatching { deviceUuidProvider(owner) }.getOrNull().orEmpty()
        if (!senderDeviceRaw.hasFscpV2Text()) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-device")
        }
        val senderDeviceUuid = normalizeFscpV2Id(senderDeviceRaw)
        val recipient = normalizeFscpV2Id(recipientUserUuid)

        val bundles = (commands.deviceBundles(FscpV2DeviceBundlesRequest(owner)) as? FscpOutcome.Completed)
            ?.value
            ?: return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle")
        val activeBundle = bundles.activeBundle
        val ownEpoch = fscpV2BundleNormalizedId(activeBundle, "keyEpochId")
            ?: return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle")
        val localDeviceKeyId = fscpV2BundleNormalizedId(activeBundle, "deviceKeyId")
            ?: return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle")
        if (fscpV2BundleNormalizedId(activeBundle, "userUuid") != owner ||
            fscpV2BundleNormalizedId(activeBundle, "deviceUuid") != senderDeviceUuid
        ) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-bundle")
        }

        val own = api.deviceList(owner)
        if (own !is FscpV2DeviceListRead.Ok) {
            val failed = own as FscpV2DeviceListRead.Failed
            return rejectedOutcome("own-devices", failed.status, failed.code)
        }
        val ownPrimary = own.primaryKeyEpochId?.takeIf { it.hasFscpV2Text() }
            ?: return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-devices")
        if (own.devices.isEmpty()) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-devices")
        }
        if (normalizeFscpV2Id(ownPrimary) != ownEpoch) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-epoch")
        }

        val ownDevices = own.devices.map {
            FscpV2RecipientDeviceRef(
                deviceUuid = normalizeFscpV2Id(it.deviceUuid),
                deviceKeyId = normalizeFscpV2Id(it.deviceKeyId),
            )
        }
        if (ownDevices.none {
                it.deviceUuid == senderDeviceUuid && it.deviceKeyId == localDeviceKeyId
            }
        ) {
            return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "own-device")
        }
        val senderDevices = ownDevices.map {
            FscpV2DeviceRefDto(
                userUuid = owner,
                deviceUuid = it.deviceUuid,
                deviceKeyId = it.deviceKeyId,
            )
        }
        val otherOwnDevices = ownDevices.filter {
            it.deviceUuid != senderDeviceUuid || it.deviceKeyId != localDeviceKeyId
        }

        val recipientApi = object : FscpV2RecipientsApi {
            override suspend fun getUserDevices(userUuid: String): FscpV2RecipientDevices =
                readRecipientDevices(userUuid, owner, ownPrimary, ownDevices)

            override suspend fun leasePreKey(
                request: FscpV2PreKeyLeaseRequest,
            ): FscpV2PreKeyLeaseResult = api.leasePreKey(request)

            override suspend fun publishedDeviceBundle(
                userUuid: String,
                deviceUuid: String,
            ): FscpV2PublishedBundleRead = api.publishedDeviceBundle(userUuid, deviceUuid)
        }
        val hasEstablishedSession: (String) -> Boolean = { deviceKeyId ->
            sessionCache.get(owner + SESSION_CACHE_SEPARATOR + deviceKeyId) != null
        }
        val peer = when (
            val prepared = FscpV2SendRecipients(recipientApi).prepare(
                recipientUserUuid = recipient,
                senderUserUuid = owner,
                senderDeviceUuid = senderDeviceUuid,
                senderKeyEpochId = ownEpoch,
                newIdempotencyKey = newIdempotencyKey,
                hasEstablishedSession = hasEstablishedSession,
                nowMillis = nowMillis,
            )
        ) {
            is FscpV2RecipientsOutcome.Prepared -> prepared.plans to prepared.receiverDevices
            is FscpV2RecipientsOutcome.Rejected ->
                return rejectedOutcome(recipientStage(prepared.stage), prepared.status, prepared.code)
            is FscpV2RecipientsOutcome.Bundle ->
                return FscpSendPlanOutcome.Failed("fscp.v2.bundle", prepared.reason.wireName())
        }

        val selfDm = recipient == owner
        val plans = if (!selfDm && otherOwnDevices.isNotEmpty()) {
            val selfCopyApi = object : FscpV2RecipientsApi {
                override suspend fun getUserDevices(userUuid: String): FscpV2RecipientDevices =
                    if (normalizeFscpV2Id(userUuid) == owner) {
                        FscpV2RecipientDevices.Ok(
                            primaryKeyEpochId = ownEpoch,
                            devices = otherOwnDevices,
                        )
                    } else {
                        readRecipientDevices(userUuid, owner, ownPrimary, ownDevices)
                    }

                override suspend fun leasePreKey(
                    request: FscpV2PreKeyLeaseRequest,
                ): FscpV2PreKeyLeaseResult = api.leasePreKey(request)

                override suspend fun publishedDeviceBundle(
                    userUuid: String,
                    deviceUuid: String,
                ): FscpV2PublishedBundleRead = api.publishedDeviceBundle(userUuid, deviceUuid)
            }
            val selfCopy = when (
                val prepared = FscpV2SendRecipients(selfCopyApi).prepare(
                    recipientUserUuid = owner,
                    senderUserUuid = owner,
                    senderDeviceUuid = senderDeviceUuid,
                    senderKeyEpochId = ownEpoch,
                    newIdempotencyKey = newIdempotencyKey,
                    hasEstablishedSession = hasEstablishedSession,
                    nowMillis = nowMillis,
                )
            ) {
                is FscpV2RecipientsOutcome.Prepared -> prepared.plans
                is FscpV2RecipientsOutcome.Rejected ->
                    return rejectedOutcome(recipientStage(prepared.stage), prepared.status, prepared.code)
                is FscpV2RecipientsOutcome.Bundle ->
                    return FscpSendPlanOutcome.Failed("fscp.v2.bundle", prepared.reason.wireName())
            }
            peer.first + selfCopy
        } else {
            peer.first
        }

        val recipients = resolveRecipients(owner, plans)
            ?: return FscpSendPlanOutcome.Failed("fscp.v2.bundle", "establish")
        return FscpSendPlanOutcome.Ready(
            FscpV2SendDmRequest(
                ownerUserUuid = owner,
                conversationUuid = conversationUuid,
                keyEpochId = ownEpoch,
                messageUuid = messageUuid,
                messageKeyId = messageKeyId,
                senderUserUuid = owner,
                senderDeviceUuid = senderDeviceUuid,
                createdAt = clientCreatedAt,
                plaintext = plaintext,
                recipients = recipients,
                senderDeviceKeyBundle = null,
                frankTagBase64Url = null,
                senderDevices = senderDevices,
                receiverDevices = peer.second,
                senderOtherEpochDevices = emptyList(),
            ),
        )
    }

    private suspend fun readRecipientDevices(
        userUuid: String,
        owner: String,
        ownPrimary: String,
        ownDevices: List<FscpV2RecipientDeviceRef>,
    ): FscpV2RecipientDevices {
        if (normalizeFscpV2Id(userUuid) == owner) {
            return FscpV2RecipientDevices.Ok(
                primaryKeyEpochId = ownPrimary,
                devices = ownDevices,
            )
        }
        return when (val read = api.deviceList(userUuid)) {
            is FscpV2DeviceListRead.Ok -> FscpV2RecipientDevices.Ok(
                primaryKeyEpochId = read.primaryKeyEpochId,
                devices = read.devices.map {
                    FscpV2RecipientDeviceRef(
                        deviceUuid = it.deviceUuid,
                        deviceKeyId = it.deviceKeyId,
                    )
                },
            )
            is FscpV2DeviceListRead.Failed -> FscpV2RecipientDevices.Failed(read.status, read.code)
        }
    }

    private suspend fun resolveRecipients(
        owner: String,
        plans: List<FscpV2HostRecipientPlan>,
    ): List<FscpV2SendRecipientDto>? {
        val recipients = ArrayList<FscpV2SendRecipientDto>()
        for (recipient in canonicalRecipients(plans)) {
            val cacheKey = owner + SESSION_CACHE_SEPARATOR + recipient.deviceKeyId
            val known = sessionCache.get(cacheKey)
            if (known != null) {
                recipients += FscpV2SendRecipientDto(
                    userUuid = recipient.plan.userUuid,
                    deviceUuid = recipient.plan.deviceUuid,
                    recipientDeviceKeyId = recipient.plan.deviceKeyId,
                    sessionId = known,
                    handshake = null,
                )
                continue
            }
            val established = commands.establishOutbound(
                FscpV2EstablishOutboundRequest(
                    ownerUserUuid = owner,
                    recipientDeviceBundleJson = recipient.plan.bundleJson,
                    recipientOneTimePreKeyId = recipient.plan.oneTimePreKeyId,
                ),
            )
            if (established !is FscpOutcome.Completed) {
                return null
            }
            val session = established.value
            sessionCache.put(cacheKey, session.sessionId)
            recipients += FscpV2SendRecipientDto(
                userUuid = recipient.plan.userUuid,
                deviceUuid = recipient.plan.deviceUuid,
                recipientDeviceKeyId = recipient.plan.deviceKeyId,
                sessionId = session.sessionId,
                handshake = session.handshake,
            )
        }
        return recipients
    }

    private data class CanonicalRecipient(
        val plan: FscpV2HostRecipientPlan,
        val userUuid: String,
        val deviceUuid: String,
        val deviceKeyId: String,
    )

    private fun canonicalRecipients(plans: List<FscpV2HostRecipientPlan>): List<CanonicalRecipient> {
        val byIdentity = LinkedHashMap<String, CanonicalRecipient>()
        for (plan in plans) {
            val userUuid = normalizeFscpV2Id(plan.userUuid)
            val deviceUuid = normalizeFscpV2Id(plan.deviceUuid)
            val identity = userUuid + SESSION_CACHE_SEPARATOR + deviceUuid
            if (byIdentity.containsKey(identity)) continue
            byIdentity[identity] = CanonicalRecipient(
                plan = plan,
                userUuid = userUuid,
                deviceUuid = deviceUuid,
                deviceKeyId = normalizeFscpV2Id(plan.deviceKeyId),
            )
        }
        return byIdentity.values.sortedWith(
            compareBy<CanonicalRecipient> { it.userUuid }.thenBy { it.deviceUuid },
        )
    }

    private companion object {
        /** NUL cannot occur in a UUID, so the composed key is unambiguous (RN `SESSION_CACHE_SEPARATOR`). */
        const val SESSION_CACHE_SEPARATOR: String = "\u0000"
    }
}

private fun fscpV2BundleNormalizedId(bundle: JsonObject, field: String): String? {
    val value = bundle.nonBlankString(field) ?: return null
    return normalizeFscpV2Id(value)
}

/** Stable server refusal of a lease request: invalid target or exhausted OPK pool (§3.3/§16). */
private const val FSCP_V2_PREKEY_LEASE_REQUEST_INVALID_CODE: String =
    "messaging.e2e.devices.prekey_lease_request_invalid"

/** Lease denial that allows the signed-pre-key fallback: exhausted/invalid target or rate limit. */
private fun fscpPreKeyLeaseDenied(status: Int, code: String?): Boolean =
    code == FSCP_V2_PREKEY_LEASE_REQUEST_INVALID_CODE || status == 429

/** First identity mismatch of a recipient bundle, or `null` when it belongs to the target. */
private fun fscpVerifyBundleIdentity(
    bundle: JsonObject,
    recipient: String,
    deviceUuid: String,
    deviceKeyId: String,
    keyEpochId: String,
): FscpV2RecipientsBundleReason? {
    if (fscpV2BundleNormalizedId(bundle, "userUuid") != recipient) {
        return FscpV2RecipientsBundleReason.BUNDLE_OWNER
    }
    if (fscpV2BundleNormalizedId(bundle, "deviceUuid") != deviceUuid) {
        return FscpV2RecipientsBundleReason.BUNDLE_DEVICE
    }
    if (fscpV2BundleNormalizedId(bundle, "deviceKeyId") != deviceKeyId) {
        return FscpV2RecipientsBundleReason.BUNDLE_DEVICE_KEY
    }
    if (fscpV2BundleNormalizedId(bundle, "keyEpochId") != keyEpochId) {
        return FscpV2RecipientsBundleReason.BUNDLE_EPOCH
    }
    return null
}

private fun recipientStage(stage: FscpV2RecipientsStage): String = when (stage) {
    FscpV2RecipientsStage.DEVICES -> "recipient-devices"
    FscpV2RecipientsStage.LEASE -> "recipient-lease"
}

private fun rejectedOutcome(stage: String, status: Int, code: String?): FscpSendPlanOutcome.Failed {
    val detail = listOfNotNull(stage, status.toString(), code?.trim()?.takeIf { it.isNotEmpty() })
        .joinToString(":")
    return FscpSendPlanOutcome.Failed("fscp.v2.rejected", detail)
}

private fun FscpV2RecipientsBundleReason.wireName(): String = when (this) {
    FscpV2RecipientsBundleReason.PARAMS -> "params"
    FscpV2RecipientsBundleReason.NO_DEVICES -> "no-devices"
    FscpV2RecipientsBundleReason.DEVICE -> "device"
    FscpV2RecipientsBundleReason.LEASE_OWNER -> "lease-owner"
    FscpV2RecipientsBundleReason.LEASE_EXPIRED -> "lease-expired"
    FscpV2RecipientsBundleReason.PRE_KEY -> "pre-key"
    FscpV2RecipientsBundleReason.BUNDLE_OWNER -> "bundle-owner"
    FscpV2RecipientsBundleReason.BUNDLE_DEVICE -> "bundle-device"
    FscpV2RecipientsBundleReason.BUNDLE_DEVICE_KEY -> "bundle-device-key"
    FscpV2RecipientsBundleReason.BUNDLE_EPOCH -> "bundle-epoch"
}

private fun String.hasFscpV2Text(): Boolean = trim().isNotEmpty()
