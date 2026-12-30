/**
 * Process-local cache of this device's own v2 send plaintexts (`FCS2-5b`, mobile slice 107b).
 *
 * A v2 send is sealed for the recipient devices only: the sending device keeps the body key
 * locally and is not a recipient of its own wire (`fscp_v2.md` §6.3). Reading that wire back
 * through `receiveDm` therefore cannot open it, so the text this device composed is remembered at
 * upload time and answered locally for own rows.
 *
 * The cache is a module-level map keyed by the normalized owner and then by the normalized
 * `messageUuid`; a lookup can also run by the wire, where the first
 * {@link FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS} characters index the record and the newest
 * `(createdAt, messageUuid)` wins a collision. Each owner is capped at
 * {@link FSCP_V2_OWN_PLAINTEXT_LIMIT} records and the oldest are pruned deterministically.
 *
 * Invariants:
 * - memory only: no AsyncStorage, no MMKV, no disk, no logs of the text or the wire;
 * - records never cross owners: the map is scoped by the normalized owner on every operation;
 * - a read never mutates the cache.
 *
 * No React Native or Expo import here, so the module runs in node vitest and in Hermes.
 */

import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

/** Own plaintexts kept per owner; beyond it the oldest `(createdAt, messageUuid)` are dropped. */
export const FSCP_V2_OWN_PLAINTEXT_LIMIT = 256;

/** Characters of the exact wire kept as the wire index; web parity (`fscp_v2.md` §6.3). */
export const FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS = 96;

/** One cached own send as the reader sees it: the text and the wire index it came from. */
export type V2OwnPlaintextRecord = Readonly<{
  messageUuid: string;
  wirePrefix: string;
  text: string;
  createdAt: string;
}>;

/** The write shape: the exact uploaded wire, from which the index prefix is derived. */
export type V2OwnPlaintextWrite = Readonly<{
  messageUuid: string;
  wire: string;
  text: string;
  createdAt: string;
}>;

/** A lookup comes from the row id, the wire the row carries, or both (id first). */
export type V2OwnPlaintextQuery = Readonly<{
  messageUuid?: string;
  wire?: string;
}>;

/** Normalized owner -> (normalized `messageUuid` -> record); process-local memory only. */
const ownPlaintextsByOwner = new Map<string, Map<string, V2OwnPlaintextRecord>>();

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function wirePrefixOf(wire: string): string {
  return wire.trim().slice(0, FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS);
}

/** Order by `(createdAt, messageUuid)` so both pruning and the wire pick are deterministic. */
function compareRecords(a: V2OwnPlaintextRecord, b: V2OwnPlaintextRecord): number {
  if (a.createdAt !== b.createdAt) {
    return a.createdAt < b.createdAt ? -1 : 1;
  }
  if (a.messageUuid !== b.messageUuid) {
    return a.messageUuid < b.messageUuid ? -1 : 1;
  }
  return 0;
}

/** Drop the oldest records beyond the cap; the owner entry goes too when it empties. */
function pruneOwner(owner: string, records: Map<string, V2OwnPlaintextRecord>): void {
  if (records.size <= FSCP_V2_OWN_PLAINTEXT_LIMIT) {
    return;
  }
  const ordered = [...records.values()].sort(compareRecords);
  const excess = records.size - FSCP_V2_OWN_PLAINTEXT_LIMIT;
  for (let index = 0; index < excess; index += 1) {
    records.delete(normalizeId(ordered[index].messageUuid));
  }
  if (records.size === 0) {
    ownPlaintextsByOwner.delete(owner);
  }
}

/**
 * Remember one own send; a repeated `(owner, messageUuid)` replaces the earlier record.
 *
 * All string fields are trimmed. A blank owner, `messageUuid`, text, `createdAt` or wire is
 * ignored: such a record could never answer a lookup and must not evict a usable one.
 */
export function recordV2OwnPlaintext(
  ownerUserUuid: string,
  record: V2OwnPlaintextWrite,
): void {
  const owner = normalizeId(ownerUserUuid);
  const messageUuid = record.messageUuid.trim();
  const text = record.text.trim();
  const createdAt = record.createdAt.trim();
  const wirePrefix = wirePrefixOf(record.wire);
  if (!owner || !messageUuid || !text || !createdAt || !wirePrefix) {
    return;
  }

  let records = ownPlaintextsByOwner.get(owner);
  if (records === undefined) {
    records = new Map();
    ownPlaintextsByOwner.set(owner, records);
  }
  records.set(
    normalizeId(messageUuid),
    Object.freeze({ messageUuid, wirePrefix, text, createdAt }),
  );
  pruneOwner(owner, records);
}

/**
 * Read the cached own plaintext of one message: the id is tried before the wire.
 *
 * A thread row carries the server-persisted `messageUuid`, which v2 mints independently of the
 * `messageUuid` inside the wire, so the wire is the reliable key there. On a wire hit the newest
 * `(createdAt, messageUuid)` wins. `null` means the cache has nothing for this owner.
 */
export function readV2OwnPlaintext(
  ownerUserUuid: string,
  query: V2OwnPlaintextQuery,
): V2OwnPlaintextRecord | null {
  const records = ownPlaintextsByOwner.get(normalizeId(ownerUserUuid));
  if (records === undefined) {
    return null;
  }

  const messageUuid = query.messageUuid?.trim();
  if (messageUuid !== undefined && messageUuid.length > 0) {
    const direct = records.get(normalizeId(messageUuid));
    if (direct !== undefined) {
      return direct;
    }
  }

  const wire = query.wire?.trim();
  if (wire === undefined || wire.length === 0) {
    return null;
  }
  const prefix = wire.slice(0, FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS);

  let best: V2OwnPlaintextRecord | null = null;
  for (const record of records.values()) {
    if (record.wirePrefix !== prefix) {
      continue;
    }
    if (best === null || compareRecords(record, best) > 0) {
      best = record;
    }
  }
  return best;
}

/** Forget one owner's cache, or every owner's cache when the argument is omitted. */
export function clearV2OwnPlaintexts(ownerUserUuid?: string): void {
  if (ownerUserUuid === undefined) {
    ownPlaintextsByOwner.clear();
    return;
  }
  ownPlaintextsByOwner.delete(normalizeId(ownerUserUuid));
}

/** The plaintext shape the thread row expects: one text block with the cached body. */
export function v2OwnPlaintextToMessage(record: V2OwnPlaintextRecord): FscpMessagePlaintext {
  return {
    type: "blocks",
    version: 1,
    blocks: [{ kind: "text", body: record.text }],
    clientCreatedAt: record.createdAt,
  };
}
