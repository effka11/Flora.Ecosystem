/**
 * Sender pins of one rendered DM thread row.
 *
 * The thread knows the row side: an inbound row must come from the peer, a self-copy row from the
 * viewer. An `fscp2:` wire carries its sender pair as top-level facts (`wire_v2.ts`), so the read
 * pins the real sender device instead of the v1 bootstrap sentinel. A pair that names the other
 * side of the thread is `invalid` and the caller fails closed; a non-v2 wire keeps the v1 path
 * untouched.
 */

import { isFscpV2WirePayload, readV2WireSenderFacts } from "@flora/client-core/fscp";

export type ThreadWireSenderResolution =
  | Readonly<{ kind: "v1" }>
  | Readonly<{ kind: "v2"; senderUserUuid: string; senderDeviceUuid: string }>
  | Readonly<{ kind: "invalid" }>;

/** `trim().toLowerCase()`: the account-id comparison rule of the whole FSCP path. */
function normalizeUserUuid(raw: string): string {
  return raw.trim().toLowerCase();
}

/**
 * Resolves the sender pair a thread row pins before opening its wire.
 *
 * `v1` leaves the existing pins to the caller, `invalid` fails closed, and `v2` returns the
 * expected sender user (normalized) with the sender device read from the wire.
 */
export function resolveThreadWireSender(args: {
  wire: string;
  isFromMe: boolean;
  viewerUserUuid: string;
  peerUserUuid: string;
}): ThreadWireSenderResolution {
  if (!isFscpV2WirePayload(args.wire)) {
    return { kind: "v1" };
  }
  const facts = readV2WireSenderFacts(args.wire);
  if (facts === null) {
    return { kind: "invalid" };
  }
  const expectedSenderUserUuid = normalizeUserUuid(
    args.isFromMe ? args.viewerUserUuid : args.peerUserUuid,
  );
  if (normalizeUserUuid(facts.senderUserUuid) !== expectedSenderUserUuid) {
    return { kind: "invalid" };
  }
  return {
    kind: "v2",
    senderUserUuid: expectedSenderUserUuid,
    senderDeviceUuid: facts.senderDeviceUuid,
  };
}
