package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.mobile.media.fscpMediaEncryptionJson

/**
 * Process-local cache of this device's own v2 send plaintexts (port of
 * `apps/mobile/lib/fscp/v2_own_plaintext.ts`).
 *
 * A v2 send is sealed for the recipient devices only: the sending device keeps the body key
 * locally and is not a recipient of its own wire (`fscp_v2.md` §6.3). Reading that wire back
 * through `receiveDm` therefore cannot open it, so the content composed on this device is
 * remembered at upload time and answered locally for own rows.
 *
 * The cache is memory only (no disk, no logs), scoped by the normalized owner on every
 * operation, capped at [FSCP_V2_OWN_PLAINTEXT_LIMIT] records per owner. The wire is indexed by
 * its first [FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS] characters; a collision is won by the
 * newest `(createdAt, messageUuid)`.
 */
internal const val FSCP_V2_OWN_PLAINTEXT_LIMIT: Int = 256
internal const val FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS: Int = 96

/** One cached own send as the reader sees it: text/media blocks, plus the wire index. */
internal data class FscpV2OwnPlaintextRecord(
    val messageUuid: String,
    val wirePrefix: String,
    val text: String?,
    val createdAt: String,
    val images: List<FscpPlaintextImage> = emptyList(),
    val voices: List<FscpPlaintextVoice> = emptyList(),
)

internal object FscpV2OwnPlaintext {
    private val byOwner = mutableMapOf<String, MutableMap<String, FscpV2OwnPlaintextRecord>>()

    private fun normalizeId(value: String): String = value.trim().lowercase()

    private fun wirePrefixOf(wire: String): String =
        wire.trim().take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)

    private fun compareRecords(
        a: FscpV2OwnPlaintextRecord,
        b: FscpV2OwnPlaintextRecord,
    ): Int {
        if (a.createdAt != b.createdAt) return if (a.createdAt < b.createdAt) -1 else 1
        if (a.messageUuid != b.messageUuid) return if (a.messageUuid < b.messageUuid) -1 else 1
        return 0
    }

    private fun pruneOwner(owner: String, records: MutableMap<String, FscpV2OwnPlaintextRecord>) {
        if (records.size <= FSCP_V2_OWN_PLAINTEXT_LIMIT) return
        val ordered = records.values.sortedWith(::compareRecords)
        val excess = records.size - FSCP_V2_OWN_PLAINTEXT_LIMIT
        for (index in 0 until excess) {
            records.remove(normalizeId(ordered[index].messageUuid))
        }
        if (records.isEmpty()) byOwner.remove(owner)
    }

    /**
     * Remember one own text send; a repeated `(owner, messageUuid)` replaces the earlier record.
     *
     * All string fields are trimmed. A blank owner, messageUuid, text, createdAt or wire is
     * ignored: such a record could never answer a lookup and must not evict a usable one.
     */
    @Synchronized
    fun record(
        ownerUserUuid: String,
        messageUuid: String,
        wire: String,
        text: String,
        createdAt: String,
    ) {
        store(ownerUserUuid, messageUuid, wire, text.trim(), emptyList(), emptyList(), createdAt)
    }

    /**
     * Remember one own send of any content: text, image blocks or both.
     *
     * Returns the stored record (for the caller's history capture) or `null` when the plaintext
     * holds no renderable block or an index field is blank.
     */
    @Synchronized
    fun record(
        ownerUserUuid: String,
        messageUuid: String,
        wire: String,
        plaintext: JsonObject,
        createdAt: String,
    ): FscpV2OwnPlaintextRecord? {
        val content = fscpPlaintextContent(plaintext) ?: return null
        return store(
            ownerUserUuid,
            messageUuid,
            wire,
            content.text,
            content.images,
            content.voices,
            createdAt,
        )
    }

    private fun store(
        ownerUserUuid: String,
        messageUuid: String,
        wire: String,
        text: String?,
        images: List<FscpPlaintextImage>,
        voices: List<FscpPlaintextVoice>,
        createdAt: String,
    ): FscpV2OwnPlaintextRecord? {
        val owner = normalizeId(ownerUserUuid)
        val message = messageUuid.trim()
        val body = text?.trim()?.takeIf { it.isNotEmpty() }
        val stamp = createdAt.trim()
        val prefix = wirePrefixOf(wire)
        if (owner.isEmpty() || message.isEmpty() || stamp.isEmpty() || prefix.isEmpty()) return null
        if (body == null && images.isEmpty() && voices.isEmpty()) return null
        val records = byOwner.getOrPut(owner) { linkedMapOf() }
        val record = FscpV2OwnPlaintextRecord(
            messageUuid = message,
            wirePrefix = prefix,
            text = body,
            createdAt = stamp,
            images = images.toList(),
            voices = voices.toList(),
        )
        records[normalizeId(message)] = record
        pruneOwner(owner, records)
        return record
    }

    /**
     * Read the cached own plaintext of one message: the id is tried before the wire.
     *
     * A thread row carries the server-persisted `messageUuid`, which v2 mints independently of
     * the `messageUuid` inside the wire, so the wire is the reliable key there. On a wire hit the
     * newest `(createdAt, messageUuid)` wins. `null` means the cache has nothing for this owner.
     */
    @Synchronized
    fun read(
        ownerUserUuid: String,
        messageUuid: String? = null,
        wire: String? = null,
    ): FscpV2OwnPlaintextRecord? {
        val records = byOwner[normalizeId(ownerUserUuid)] ?: return null
        val message = messageUuid?.trim().orEmpty()
        if (message.isNotEmpty()) {
            records[normalizeId(message)]?.let { return it }
        }
        val trimmedWire = wire?.trim().orEmpty()
        if (trimmedWire.isEmpty()) return null
        val prefix = trimmedWire.take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
        var best: FscpV2OwnPlaintextRecord? = null
        for (record in records.values) {
            if (record.wirePrefix != prefix) continue
            if (best == null || compareRecords(record, best) > 0) best = record
        }
        return best
    }

    /** Forget one owner's cache, or every owner's cache when the argument is omitted. */
    @Synchronized
    fun clear(ownerUserUuid: String? = null) {
        if (ownerUserUuid == null) {
            byOwner.clear()
            return
        }
        byOwner.remove(normalizeId(ownerUserUuid))
    }

    /** The message plaintext shape the thread row and history entry expect. */
    fun toMessage(record: FscpV2OwnPlaintextRecord): JsonObject =
        buildJsonObject {
            put("type", "blocks")
            put("version", 1)
            put(
                "blocks",
                buildJsonArray {
                    record.text?.let { body ->
                        add(buildJsonObject {
                            put("kind", "text")
                            put("body", body)
                        })
                    }
                    for (image in record.images) {
                        add(buildJsonObject {
                            put("kind", "image")
                            put("assetUuid", image.assetUuid)
                            put("contentType", image.contentType)
                            put("encryption", fscpMediaEncryptionJson(image.encryption))
                        })
                    }
                    for (voice in record.voices) {
                        add(buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", voice.assetUuid)
                            put("durationMs", voice.durationMs)
                            put("waveform", buildJsonArray { voice.waveform.forEach { add(JsonPrimitive(it)) } })
                            put("contentType", voice.contentType)
                            put("encryption", fscpMediaEncryptionJson(voice.encryption))
                        })
                    }
                },
            )
            put("clientCreatedAt", record.createdAt)
        }
}
