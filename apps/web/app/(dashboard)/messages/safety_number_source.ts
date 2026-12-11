/**
 * Peer v2 safety-number identity of an open DM thread (`fscp_v2.md` §9).
 *
 * Only a successfully decrypted inbound `fscp2:` wire is a trusted identity source: the facade
 * verified the envelope signature before the plaintext reached `decryptedById`. The newest such
 * wire wins; own rows, undecrypted rows and malformed envelopes resolve to `null` instead of
 * throwing, and the input is never mutated.
 */

import type { SafetyNumberV2Identity } from "@/lib/fscp/facade";
import { v2PeerIdentityFromWire } from "@/lib/fscp/v2_safety_number_identity";

/** Minimal thread row shape the scanner needs; `MessageThreadItemDto` is structurally compatible. */
export type ThreadWireRow = Readonly<{
  messageUuid: string;
  isFromMe: boolean;
  encryptedForMe: string | null | undefined;
}>;

/** Newest decrypted inbound wire that carries a sender device-key bundle, or `null`. */
export function peerV2IdentityFromThread(
  messages: readonly ThreadWireRow[],
  decryptedById: Readonly<Record<string, unknown>>,
): SafetyNumberV2Identity | null {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const row = messages[i];
    if (!row || row.isFromMe) continue;
    if (!decryptedById[row.messageUuid]) continue;
    const wire = row.encryptedForMe?.trim();
    if (!wire) continue;
    const identity = v2PeerIdentityFromWire(wire);
    if (identity !== null) return identity;
  }
  return null;
}
