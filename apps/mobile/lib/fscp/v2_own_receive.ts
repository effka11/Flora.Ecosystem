/**
 * Own-row fast path in front of the v2 thread receive (`FCS2-5b`, mobile slice 107b).
 *
 * The sending device is not a recipient of its own v2 wire (§6.3), so `receiveDm` cannot open an
 * own row. This adapter recognises such a row from the wire itself: when the envelope names the
 * owner as the sender, the plaintext recorded at upload time is answered locally and the host is
 * not touched. Every other row is delegated to the base receive unchanged: a peer sender, an
 * unreadable envelope, a non-`fscp2:` wire, a cache miss, and any error inside the own path.
 *
 * The adapter reads the cache only; it never writes to it, never stores the wire and never logs
 * either the wire or the plaintext. A base rejection propagates as is, so the caller keeps the
 * error semantics it had before the adapter existed.
 *
 * No protocol, storage or React Native import here, so the layer runs in node vitest and in
 * Hermes.
 */

import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

import {
  v2OwnPlaintextToMessage,
  readV2OwnPlaintext,
} from "./v2_own_plaintext";
import { isFscpV2WirePayload, readV2WireSenderFacts } from "./v2_wire";

/** The owner the cache is scoped by, plus the unchanged receive this adapter wraps. */
export type V2OwnReceiveDeps = Readonly<{
  ownerUserUuid: string;
  base: (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null>;
}>;

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/**
 * Bind the own fast path to one owner and the base receive.
 *
 * The own path only runs for an `fscp2:` wire whose readable sender facts name the owner; it
 * answers the cached plaintext on a hit and reports `null` on a miss or on any error inside the
 * path, in which case the base receive decides. The base is called exactly once per row.
 */
export function createV2OwnReceive(
  deps: V2OwnReceiveDeps,
): (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null> {
  const owner = normalizeId(deps.ownerUserUuid);

  /** The cached own plaintext, or `null` when the row is not an openable own row. */
  const readOwn = (m: MsgMessageDto, wire: string): FscpMessagePlaintext | null => {
    try {
      const facts = readV2WireSenderFacts(wire);
      if (facts === null || normalizeId(facts.senderUserUuid) !== owner) {
        return null;
      }
      const record = readV2OwnPlaintext(deps.ownerUserUuid, {
        messageUuid: m.messageUuid,
        wire,
      });
      return record === null ? null : v2OwnPlaintextToMessage(record);
    } catch {
      // Any failure of the own path falls back to the base receive.
      return null;
    }
  };

  return async (m: MsgMessageDto): Promise<FscpMessagePlaintext | null> => {
    const wire = m.encryptedPayload?.trim();
    if (!wire || !isFscpV2WirePayload(wire)) {
      return deps.base(m);
    }
    const own = readOwn(m, wire);
    return own ?? deps.base(m);
  };
}
