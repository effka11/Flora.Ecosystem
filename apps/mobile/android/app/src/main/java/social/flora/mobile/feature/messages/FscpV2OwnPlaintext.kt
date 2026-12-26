package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Process-local cache of this device's own v2 send plaintexts (port of
 * `apps/mobile/lib/fscp/v2_own_plaintext.ts`).
 *
 * A v2 send is sealed for the recipient devices only: the sending device keeps the body key
 * locally and is not a recipient of its own wire (`fscp_v2.md` §6.3). Reading that wire back
 * through `receiveDm` therefore cannot open it, so the text composed on this device is
 * remembered at upload time and answered locally for own rows.
 *
 * The cache is memory only (no disk, no logs), scoped by the normalized owner on every
 * operation, capped at [FSCP_V2_OWN_PLAINTEXT_LIMIT] records per owner. The wire is indexed by
 * its first [FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS] characters; a collision is won by the
 * newest `(createdAt, messageUuid)`.
 */
internal const val FSCP_V2_OWN_PLAINTEXT_LIMIT: Int = 256
internal const val FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS: Int = 96

/** One cached own send as the reader sees it: the text and the wire index it came from. */
internal data class FscpV2OwnPlaintextRecord(
    val messageUuid: String,
    val wirePrefix: String,
    val text: String,
    val createdAt: String,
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
     * Remember one own send; a repeated `(owner, messageUuid)` replaces the earlier record.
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
        val owner = normalizeId(ownerUserUuid)
        val message = messageUuid.trim()
        val body = text.trim()
        val stamp = createdAt.trim()
        val prefix = wirePrefixOf(wire)
        if (owner.isEmpty() || message.isEmpty() || body.isEmpty() || stamp.isEmpty() || prefix.isEmpty()) {
            return
        }
        val records = byOwner.getOrPut(owner) { linkedMapOf() }
        records[normalizeId(message)] = FscpV2OwnPlaintextRecord(
            messageUuid = message,
            wirePrefix = prefix,
            text = body,
            createdAt = stamp,
        )
        pruneOwner(owner, records)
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

    /** The message plaintext shape the thread row expects: one text block with the cached body. */
    fun toMessage(record: FscpV2OwnPlaintextRecord): JsonObject =
        buildJsonObject {
            put("type", "blocks")
            put("version", 1)
            put(
                "blocks",
                buildJsonArray {
                    add(buildJsonObject {
                        put("kind", "text")
                        put("body", record.text)
                    })
                },
            )
            put("clientCreatedAt", record.createdAt)
        }
}
