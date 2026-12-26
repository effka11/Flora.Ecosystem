package social.flora.mobile.feature.messages

import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import social.flora.ffi.contracts.BridgeHttpMethod

/**
 * Client API of the encrypted chat history backup v2 (`fscp_v2.md` §10.5), port of
 * `packages/flora_client_core/src/fscp/history_backup_api.ts`.
 *
 * The server stores one opaque record per account. Sealing and opening happen entirely on the
 * client with the account password or cached key material; the password is never stored and no
 * plaintext or key material is ever logged.
 */
internal const val V2_HISTORY_BACKUP_PATH: String = "/api/messaging/e2e/history-backup"
internal const val V2_HISTORY_BACKUP_MAX_CONFLICT_RETRIES: Int = 3

/** The cached key material does not match the KDF block of the stored record. */
internal class FscpV2HistoryBackupKeyMismatchException(
    message: String = "history backup key does not match the stored record.",
) : Exception(message)

/** HTTP failure of the history backup API with its stable status and optional server code. */
internal class FscpV2HistoryBackupHttpException(
    message: String,
    val status: Int,
    val code: String?,
) : Exception(message)

internal fun normalizeHistoryBackupOwner(ownerUserUuid: String): String =
    ownerUserUuid.trim().lowercase()

private fun historyBackupPath(deviceUuid: String): String {
    val device = deviceUuid.trim()
    require(device.isNotEmpty()) { "deviceUuid is required for the history backup API." }
    return "$V2_HISTORY_BACKUP_PATH?deviceUuid=${encodeMessagesSegment(device)}"
}

private fun historyBackupError(
    response: FscpV2HttpResponse,
    scope: String,
): FscpV2HistoryBackupHttpException {
    val obj = response.body as? JsonObject
    val code = obj?.stringField("code") ?: obj?.stringField("Code")
    return FscpV2HistoryBackupHttpException(
        message = if (code != null) "$scope failed: ${response.status} $code" else "$scope failed: ${response.status}",
        status = response.status,
        code = code,
    )
}

private fun isHistoryBackupConflict(error: Throwable): Boolean =
    error is FscpV2HistoryBackupHttpException && error.status == 409

internal fun isSameHistoryBackupKdfV2(
    left: FscpHistoryBackupKdf,
    right: FscpHistoryBackupKdf,
): Boolean =
    left.name == right.name &&
        left.memoryKiB == right.memoryKiB &&
        left.iterations == right.iterations &&
        left.parallelism == right.parallelism &&
        left.saltBase64Url == right.saltBase64Url

private fun parseKeyMaterialOrThrow(material: FscpHistoryBackupKeyMaterial): FscpHistoryBackupKeyMaterial =
    parseHistoryBackupKeyMaterialV2(material.toJson())
        ?: throw IllegalStateException("history-backup: malformed key material.")

private fun keyBytesOfHistoryMaterial(material: FscpHistoryBackupKeyMaterial): ByteArray {
    val key = decodeStrictHistoryBase64UrlOrNull(
        kotlinx.serialization.json.JsonPrimitive(material.keyBase64Url),
        FSCP_V2_HISTORY_KEY_BYTES,
        canonical = true,
    ) ?: throw IllegalStateException("history-backup: malformed key material.")
    return key
}

/**
 * Derive serializable key material from the account password.
 *
 * With [kdf] the key follows the stored record's parameters; without it the deterministic
 * default KDF of [ownerUserUuid] is used when given, so every device of the account derives the
 * same key for a not-yet-created record; a random salt remains the fallback without an owner.
 */
internal suspend fun createHistoryBackupKeyMaterialV2(
    password: String,
    kdf: FscpHistoryBackupKdf? = null,
    ownerUserUuid: String? = null,
): FscpHistoryBackupKeyMaterial {
    val owner = ownerUserUuid?.let(::normalizeHistoryBackupOwner).orEmpty()
    val resolvedKdf = when {
        kdf != null -> validateKdf(kdf.toJson())
        owner.isNotEmpty() -> defaultHistoryBackupKdfV2(owner)
        else -> defaultRandomHistoryBackupKdfV2()
    }
    val key = deriveHistoryBackupKeyV2(password, resolvedKdf)
    return FscpHistoryBackupKeyMaterial(
        keyBase64Url = fscpHistoryBase64Url(key),
        kdf = resolvedKdf,
    )
}

/** `GET .../history-backup`: the parsed outer record, or `null` on 404. */
internal suspend fun fetchHistoryBackupRecordV2(
    transport: FscpV2Transport,
    deviceUuid: String,
): FscpHistoryBackupRecord? {
    val response = transport.request(BridgeHttpMethod.GET, historyBackupPath(deviceUuid), null)
    if (response.status == 404) return null
    if (response.status !in 200..299) throw historyBackupError(response, "history-backup")
    val body = response.body as? JsonObject
        ?: throw IllegalStateException("history-backup: malformed response.")
    return parseHistoryBackupRecordV2(body["historyBackup"])
}

/** `POST .../history-backup`: upload one sealed outer record. */
internal suspend fun uploadHistoryBackupRecordV2(
    transport: FscpV2Transport,
    record: FscpHistoryBackupRecord,
    deviceUuid: String,
) {
    val response = transport.request(BridgeHttpMethod.POST, historyBackupPath(deviceUuid), record.toJson())
    if (response.status !in 200..299) throw historyBackupError(response, "history-backup")
}

/**
 * Open one fetched record with cached key material, without the account password.
 *
 * A record re-sealed under another password throws [FscpV2HistoryBackupKeyMismatchException] so
 * the caller can re-derive.
 */
internal fun openHistoryBackupRecordWithKeyV2(
    ownerUserUuid: String,
    record: FscpHistoryBackupRecord,
    keyMaterial: FscpHistoryBackupKeyMaterial,
): FscpHistoryBackupOpened {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    require(owner.isNotEmpty()) { "ownerUserUuid is required for the history backup API." }
    val material = parseKeyMaterialOrThrow(keyMaterial)
    if (!isSameHistoryBackupKdfV2(record.kdf, material.kdf)) {
        throw FscpV2HistoryBackupKeyMismatchException()
    }
    return openHistoryBackupRecordV2(
        record = record.toJson(),
        key = keyBytesOfHistoryMaterial(material),
        expectedUserUuid = owner,
    )
}

internal suspend fun mergeHistoryBackupEntriesWithRecord(
    transport: FscpV2Transport,
    ownerUserUuid: String,
    keyMaterial: FscpHistoryBackupKeyMaterial,
    deviceUuid: String,
    primaryKeyEpochId: String,
    entries: List<FscpHistoryBackupEntry>,
    existingRecord: FscpHistoryBackupRecord?,
    historyBackupKeyId: String? = null,
    newUuid: () -> String = { UUID.randomUUID().toString() },
    now: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupRecord {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    val material = parseKeyMaterialOrThrow(keyMaterial)
    var existingEntries: List<FscpHistoryBackupEntry> = emptyList()
    var historyRevision = 1L
    var keyId = historyBackupKeyId ?: newUuid()
    var createdAt = now()
    var kdf = material.kdf
    if (existingRecord != null) {
        val opened = openHistoryBackupRecordWithKeyV2(
            ownerUserUuid = owner,
            record = existingRecord,
            keyMaterial = material,
        )
        existingEntries = opened.plaintext.entries
        historyRevision = existingRecord.historyRevision + 1L
        keyId = existingRecord.historyBackupKeyId
        createdAt = existingRecord.createdAt
        kdf = existingRecord.kdf
    }
    val updatedAt = now()
    val plaintext = mergeHistoryBackupPlaintextV2(
        userUuid = owner,
        primaryKeyEpochId = primaryKeyEpochId.trim(),
        existing = existingEntries,
        incoming = entries,
    )
    val record = sealHistoryBackupRecordV2(
        plaintext = plaintext,
        key = keyBytesOfHistoryMaterial(material),
        historyRevision = historyRevision,
        historyBackupKeyId = keyId,
        createdAt = createdAt,
        updatedAt = updatedAt,
        kdf = kdf,
    )
    uploadHistoryBackupRecordV2(transport, record, deviceUuid)
    return record
}

/**
 * Merge entries into the stored history using cached key material instead of the password.
 *
 * A record sealed under another KDF throws [FscpV2HistoryBackupKeyMismatchException] without
 * overwriting; 409 revision conflicts retry against the latest record.
 */
internal suspend fun mergeHistoryBackupEntriesWithKeyV2(
    transport: FscpV2Transport,
    ownerUserUuid: String,
    keyMaterial: FscpHistoryBackupKeyMaterial,
    deviceUuid: String,
    primaryKeyEpochId: String,
    entries: List<FscpHistoryBackupEntry>,
    historyBackupKeyId: String? = null,
    newUuid: () -> String = { UUID.randomUUID().toString() },
    now: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupRecord {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    require(owner.isNotEmpty()) { "ownerUserUuid is required for the history backup API." }
    val material = parseKeyMaterialOrThrow(keyMaterial)
    var lastError: Throwable? = null
    repeat(V2_HISTORY_BACKUP_MAX_CONFLICT_RETRIES) {
        try {
            val existing = fetchHistoryBackupRecordV2(transport, deviceUuid)
            return mergeHistoryBackupEntriesWithRecord(
                transport = transport,
                ownerUserUuid = owner,
                keyMaterial = material,
                deviceUuid = deviceUuid,
                primaryKeyEpochId = primaryKeyEpochId,
                entries = entries,
                existingRecord = existing,
                historyBackupKeyId = historyBackupKeyId,
                newUuid = newUuid,
                now = now,
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            lastError = error
            if (!isHistoryBackupConflict(error)) throw error
        }
    }
    throw lastError ?: IllegalStateException("history-backup: merge failed.")
}

/**
 * Merge entries into the stored history, deriving the key from the account password.
 *
 * An existing record is opened with the account password and its own KDF so history is never
 * silently overwritten by a key that cannot open it; a missing record uses the owner default KDF.
 */
internal suspend fun mergeHistoryBackupEntriesV2(
    transport: FscpV2Transport,
    ownerUserUuid: String,
    password: String,
    deviceUuid: String,
    primaryKeyEpochId: String,
    entries: List<FscpHistoryBackupEntry>,
    historyBackupKeyId: String? = null,
    newUuid: () -> String = { UUID.randomUUID().toString() },
    now: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupRecord {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    require(owner.isNotEmpty()) { "ownerUserUuid is required for the history backup API." }
    var lastError: Throwable? = null
    repeat(V2_HISTORY_BACKUP_MAX_CONFLICT_RETRIES) {
        try {
            val existing = fetchHistoryBackupRecordV2(transport, deviceUuid)
            val keyMaterial = createHistoryBackupKeyMaterialV2(
                password = password,
                kdf = existing?.kdf,
                ownerUserUuid = owner,
            )
            return mergeHistoryBackupEntriesWithRecord(
                transport = transport,
                ownerUserUuid = owner,
                keyMaterial = keyMaterial,
                deviceUuid = deviceUuid,
                primaryKeyEpochId = primaryKeyEpochId,
                entries = entries,
                existingRecord = existing,
                historyBackupKeyId = historyBackupKeyId,
                newUuid = newUuid,
                now = now,
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            lastError = error
            if (!isHistoryBackupConflict(error)) throw error
        }
    }
    throw lastError ?: IllegalStateException("history-backup: merge failed.")
}

/** Build one entry from the exact wire and its decrypted plaintext, then merge it. */
internal suspend fun appendHistoryBackupEntryV2(
    transport: FscpV2Transport,
    ownerUserUuid: String,
    password: String,
    deviceUuid: String,
    primaryKeyEpochId: String,
    wire: String,
    plaintext: JsonElement?,
    createdAt: String? = null,
    historyBackupKeyId: String? = null,
    newUuid: () -> String = { UUID.randomUUID().toString() },
    now: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupRecord {
    val entry = buildHistoryBackupEntryV2(
        wire = wire,
        plaintext = plaintext,
        createdAt = createdAt,
        nowIso = now,
    )
    return mergeHistoryBackupEntriesV2(
        transport = transport,
        ownerUserUuid = ownerUserUuid,
        password = password,
        deviceUuid = deviceUuid,
        primaryKeyEpochId = primaryKeyEpochId,
        entries = listOf(entry),
        historyBackupKeyId = historyBackupKeyId,
        newUuid = newUuid,
        now = now,
    )
}
