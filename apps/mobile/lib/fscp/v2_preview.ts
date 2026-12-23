/**
 * Incoming-list preview from one `fscp2:` wire (`FCS2-5b`, mobile slices 107a/108b).
 *
 * The messages list needs one line of text per conversation, while the receive stack yields the
 * whole normalized plaintext. This layer gates the wire with the SoT predicate, answers a wire
 * this device sent itself from the owner-scoped read-only plaintext cache, and opens any other
 * wire through {@link createV2WireReceive}, picking the first non-blank text block. The receive
 * runs on the non-persisting `fscp.v2.receivePreview` command, so a list preview never writes
 * sessions, replay state or identity anchors. The cache holds only own accepted sends and is
 * queried by the exact wire (its 96-character prefix); this layer never writes to it. No text
 * block, a dropped or rejected verdict, unreadable sender facts, an unavailable host and every
 * host failure yield `null`, so the list keeps its own placeholder. A non-`fscp2:` wire stays
 * `null` without a host call.
 *
 * This layer owns no storage, retry or logging of its own: the wire receive owns the host
 * contract and `v2_own_plaintext` owns the owner-scoped records.
 */

import { isFscpV2WirePayload, type FscpMessagePlaintext } from "@flora/client-core/fscp";

import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { readV2OwnPlaintext } from "./v2_own_plaintext";
import {
  createV2WireReceive,
  type V2ThreadSenderFactsSeam,
  type V2WireReceiveDeps,
} from "./v2_wire_receive";

/**
 * The owner whose key material opens the wire, plus the lazy preview host and clock seams.
 *
 * The host exposes only the non-persisting `receiveDmPreview`; the durable `receiveDm` is not
 * part of this seam on purpose, so the list preview cannot reach the persisting path.
 */
export type V2PreviewDeps = Readonly<{
  ownerUserUuid: string;
  host: () => Pick<FscpV2Host, "receiveDmPreview"> | null;
  nowUnixSeconds?: () => number;
  senderFacts?: V2ThreadSenderFactsSeam;
  lookupHistoryPlaintext?: (wire: string) => Promise<FscpMessagePlaintext | null>;
  onPlaintext?: (wire: string, plaintext: FscpMessagePlaintext) => void;
}>;

/**
 * Bind the preview entry to one owner.
 *
 * A non-`fscp2:` wire is `null` without a host call. An own send already remembered in the
 * owner-scoped cache answers its exact wire before any host call; otherwise a v2 wire that opens
 * to a plaintext yields the trimmed body of its first text block with non-blank body.
 */
export function createV2Preview(
  deps: V2PreviewDeps,
): (wire: string) => Promise<string | null> {
  const receiveDeps: V2WireReceiveDeps = {
    ownerUserUuid: deps.ownerUserUuid,
    host: () => {
      const host = deps.host();
      return host === null ? null : { receiveDm: (request) => host.receiveDmPreview(request) };
    },
    nowUnixSeconds: deps.nowUnixSeconds,
    senderFacts: deps.senderFacts,
    ...(deps.lookupHistoryPlaintext !== undefined
      ? { lookupHistoryPlaintext: deps.lookupHistoryPlaintext }
      : {}),
    ...(deps.onPlaintext !== undefined ? { onPlaintext: deps.onPlaintext } : {}),
  };
  const receiveWire = createV2WireReceive(receiveDeps);

  return async (wire: string): Promise<string | null> => {
    const trimmed = wire.trim();
    if (!isFscpV2WirePayload(trimmed)) {
      return null;
    }

    const own = readV2OwnPlaintext(deps.ownerUserUuid, { wire: trimmed });
    if (own !== null) {
      return own.text;
    }

    try {
      const plaintext = await receiveWire(trimmed);
      if (plaintext === null) {
        return null;
      }
      for (const block of plaintext.blocks) {
        if (block.kind !== "text") continue;
        const body = block.body.trim();
        if (body.length > 0) {
          return body;
        }
      }
      return null;
    } catch {
      // The receive seam returns null instead of throwing; a breach must not break the list.
      return null;
    }
  };
}
