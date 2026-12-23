/**
 * Thread-path adapter from one stored message row to a v2 plaintext (mobile slice 101c).
 *
 * `useThreadMessageDecrypt` hands whole `MsgMessageDto` rows to its v2 seam, while the v2 stack
 * works on an exact wire. This layer extracts the trimmed wire and forwards it unchanged to the
 * wire-level receive in {@link createV2WireReceive}; every guard, the sender facts and the host
 * round-trip live there. An empty `encryptedPayload`, a non-`fscp2:` wire, a wire without sender
 * ids and an unavailable host all resolve to `null` without a host call.
 *
 * The public API stays the thread-shaped one: the sender-fact seam is re-exported from the wire
 * layer, so existing callers keep their imports. The optional identity sink is forwarded to the
 * wire layer unchanged; a row without a wire never reaches it. No protocol, storage, retry,
 * logging or caching here, so the module runs in node vitest and in Hermes.
 */

import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";

import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2WireReceive,
  type V2ReceiveIdentityInfo,
  type V2ThreadSenderFactsSeam,
} from "./v2_wire_receive";

export type { V2ThreadSenderFactsSeam };

/** The owner whose key material opens the wire, plus the lazy host, clock and identity seams. */
export type V2ThreadReceiveDeps = Readonly<{
  ownerUserUuid: string;
  host: () => Pick<FscpV2Host, "receiveDm"> | null;
  nowUnixSeconds?: () => number;
  senderFacts?: V2ThreadSenderFactsSeam;
  onIdentity?: (info: V2ReceiveIdentityInfo) => void;
  lookupHistoryPlaintext?: (wire: string) => Promise<FscpMessagePlaintext | null>;
  onPlaintext?: (wire: string, plaintext: FscpMessagePlaintext) => void;
}>;

/**
 * Bind the thread seam to one owner.
 *
 * A row without a trimmed wire is `null`; every other row goes through the wire-level receive,
 * which forwards the exact trimmed wire and maps the closed outcome.
 */
export function createV2ThreadReceive(
  deps: V2ThreadReceiveDeps,
): (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null> {
  const receiveWire = createV2WireReceive(deps);

  return async (m: MsgMessageDto): Promise<FscpMessagePlaintext | null> => {
    const wire = m.encryptedPayload?.trim();
    if (!wire) {
      return null;
    }
    return receiveWire(wire);
  };
}
