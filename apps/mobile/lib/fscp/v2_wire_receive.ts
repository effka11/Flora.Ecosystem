/**
 * Wire-level receive of one `fscp2:` envelope (`FCS2-5b`, mobile slices 101c/107a).
 *
 * This layer owns the full inbound semantics of a v2 wire and knows nothing about stored rows:
 * the caller hands over the exact wire. A non-`fscp2:` wire, a wire whose envelope carries no
 * sender ids, or an unavailable host resolves to `null` before the host is touched. The trimmed
 * wire and the sender ids decoded from it are forwarded unchanged.
 *
 * Sender facts come from the injected registry resolver when one is wired in; without it the
 * request keeps the solid defaults the web path uses: the server accepted this wire for this
 * viewer, so it has already checked the device status, the epoch and the revision window. A
 * resolver throw is fail-open for the same reason, and the resolver is never called for a non-v2
 * wire, a wire without sender ids, or an unavailable host. `opened` and `stored` yield the
 * normalized plaintext; `dropped`, `rejected`, a malformed plaintext, a throwing host factory or
 * clock and any host failure yield `null`. The closed receive verdict maps every host throw to
 * `failed`, so a broken native module never stalls the caller and no raw rejection leaves this
 * layer.
 *
 * The optional identity sink reports the D54 sender-identity verdict of the wire that reached the
 * host: `bound`/`firstContact` for an opened or stored envelope that carried a verified sender
 * bundle, and `rebind` for the stable key-change code. The sink is isolated, so a throwing
 * listener never changes the returned plaintext and never turns a success into `null`.
 *
 * No protocol, storage, retry, logging or caching here, and the host is a lazy injected seam, so
 * the module runs in node vitest and in Hermes.
 */

import {
  normalizeFscpMessagePlaintext,
  type FscpMessagePlaintext,
} from "@flora/client-core/fscp";

import type { FscpV2ReceiveDmRequest } from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { createV2Receive } from "./v2_receive";
import type { V2SenderFacts } from "./v2_sender_facts";
import { isFscpV2WirePayload, readV2WireSenderFacts } from "./v2_wire";

/** The registry-backed sender-fact seam; `createV2SenderFactsResolver` is the production one. */
export type V2ThreadSenderFactsSeam = Readonly<{
  resolve(
    ownerUserUuid: string,
    senderUserUuid: string,
    senderDeviceUuid: string,
  ): Promise<V2SenderFacts>;
}>;

/**
 * The D54 verdict of one receive, as the warning layer needs it: the sender pair and the relation
 * of the verified identity to the pinned anchor. `rebind` is the stable key-change error.
 */
export type V2ReceiveIdentityInfo = Readonly<{
  verdict: "bound" | "firstContact" | "rebind";
  userUuid: string;
  deviceUuid: string;
}>;

/** The owner whose key material opens the wire, plus the lazy host, clock and identity seams. */
export type V2WireReceiveDeps = Readonly<{
  ownerUserUuid: string;
  host: () => Pick<FscpV2Host, "receiveDm"> | null;
  nowUnixSeconds?: () => number;
  senderFacts?: V2ThreadSenderFactsSeam;
  onIdentity?: (info: V2ReceiveIdentityInfo) => void;
  /** Encrypted-history fallback for an old or own other-device wire; best-effort. */
  lookupHistoryPlaintext?: (wire: string) => Promise<FscpMessagePlaintext | null>;
  /** Record a successfully opened plaintext under its exact wire; best-effort. */
  onPlaintext?: (wire: string, plaintext: FscpMessagePlaintext) => void;
}>;

/** Solid sender facts the web path ships: the accepting server already checked them. */
const SOLID_SENDER_FACTS: V2SenderFacts = Object.freeze({
  senderDeviceStatus: "active",
  senderEpochCurrent: true,
});

function defaultNowUnixSeconds(): number {
  return Math.floor(Date.now() / 1000);
}

/**
 * Read the sender facts from the optional registry resolver.
 *
 * Fail-open: the resolver never rejects by contract, yet a breach must not drop an already
 * accepted wire, so a throw falls back to the solid defaults.
 */
async function readSenderFacts(
  seam: V2ThreadSenderFactsSeam | undefined,
  ownerUserUuid: string,
  senderUserUuid: string,
  senderDeviceUuid: string,
): Promise<V2SenderFacts> {
  if (seam === undefined) {
    return SOLID_SENDER_FACTS;
  }
  try {
    return await seam.resolve(ownerUserUuid, senderUserUuid, senderDeviceUuid);
  } catch {
    return SOLID_SENDER_FACTS;
  }
}

/**
 * Report one identity verdict without letting a listener break the receive.
 *
 * The warning queue is best-effort: its failure must neither replace the plaintext nor turn a
 * successful open into `null`, so the sink runs in its own guard.
 */
function notifyIdentity(
  sink: ((info: V2ReceiveIdentityInfo) => void) | undefined,
  info: V2ReceiveIdentityInfo,
): void {
  if (sink === undefined) {
    return;
  }
  try {
    sink(info);
  } catch {
    // A broken warning sink never changes the receive result.
  }
}

/**
 * Bind the receive entry to one owner.
 *
 * Only an `fscp2:` wire with readable sender facts reaches the host; every other wire is `null`
 * without a host call. The request carries the resolver facts or the solid defaults, and every
 * failure stays inside this layer as `null`. The identity sink sees only a verdict the host
 * actually produced: `opened`/`stored` with a verified bundle, or the stable rebind code.
 */
export function createV2WireReceive(
  deps: V2WireReceiveDeps,
): (wire: string) => Promise<FscpMessagePlaintext | null> {
  const nowUnixSeconds = deps.nowUnixSeconds ?? defaultNowUnixSeconds;

  return async (wire: string): Promise<FscpMessagePlaintext | null> => {
    try {
      const trimmed = wire.trim();
      if (!isFscpV2WirePayload(trimmed)) {
        return null;
      }

      const facts = readV2WireSenderFacts(trimmed);
      if (facts === null) {
        return null;
      }

      const historyFallback = async (): Promise<FscpMessagePlaintext | null> => {
        if (deps.lookupHistoryPlaintext === undefined) {
          return null;
        }
        try {
          const cached = await deps.lookupHistoryPlaintext(trimmed);
          return cached === null ? null : normalizeFscpMessagePlaintext(cached);
        } catch {
          return null;
        }
      };

      const host = deps.host();
      if (host === null) {
        return await historyFallback();
      }

      const senderFacts = await readSenderFacts(
        deps.senderFacts,
        deps.ownerUserUuid,
        facts.senderUserUuid,
        facts.senderDeviceUuid,
      );

      const request: FscpV2ReceiveDmRequest = {
        ownerUserUuid: deps.ownerUserUuid,
        wire: trimmed,
        senderUserUuid: facts.senderUserUuid,
        senderDeviceUuid: facts.senderDeviceUuid,
        senderDeviceStatus: senderFacts.senderDeviceStatus,
        senderEpochCurrent: senderFacts.senderEpochCurrent,
        senderBundleRevisionRetained: true,
        receivedAtUnixSeconds: nowUnixSeconds(),
      };

      const outcome = await createV2Receive(host).receive(request);
      if (outcome.kind === "rebind") {
        notifyIdentity(deps.onIdentity, {
          verdict: "rebind",
          userUuid: facts.senderUserUuid,
          deviceUuid: facts.senderDeviceUuid,
        });
        return null;
      }
      if (outcome.kind !== "opened" && outcome.kind !== "stored") {
        return await historyFallback();
      }

      if (outcome.identityVerdict !== null && outcome.senderIdentity !== null) {
        notifyIdentity(deps.onIdentity, {
          verdict: outcome.identityVerdict,
          userUuid: outcome.senderIdentity.userUuid,
          deviceUuid: facts.senderDeviceUuid,
        });
      }

      const plaintext = normalizeFscpMessagePlaintext(outcome.plaintext);
      try {
        deps.onPlaintext?.(trimmed, plaintext);
      } catch {
        // History capture never changes the receive result.
      }
      return plaintext;
    } catch {
      // A malformed plaintext, a throwing host factory or clock never reaches the caller.
      return null;
    }
  };
}
