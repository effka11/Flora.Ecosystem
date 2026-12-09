/**
 * Thread-path adapter from one stored message row to a v2 plaintext (mobile slice 101c).
 *
 * `useThreadMessageDecrypt` hands whole `MsgMessageDto` rows to its v2 seam, while the v2 stack
 * works on an exact wire plus verified sender facts. This layer bridges the two: a row without an
 * `fscp2:` wire, or with a wire whose envelope carries no sender ids, resolves to `null` before the
 * host is touched. The trimmed wire and the facts decoded from it are forwarded unchanged.
 *
 * Sender facts come from the injected registry resolver when one is wired in; without it the
 * request keeps the solid defaults the web path uses: the server accepted this wire for this
 * viewer, so it has already checked the device status, the epoch and the revision window. A
 * resolver throw is fail-open for the same reason, and the resolver is never called for a non-v2
 * wire, a wire without sender ids, or an unavailable host. `opened` and `stored` yield the
 * normalized plaintext; `dropped`, `rejected`, a malformed plaintext and any host failure yield
 * `null`. The harness maps every host throw to the closed `failed` verdict, so a broken native
 * module never stalls the thread and no raw rejection leaves this layer.
 *
 * No protocol, storage, retry, logging or caching here, and the host is a lazy injected seam, so
 * the module runs in node vitest and in Hermes.
 */

import type { MsgMessageDto } from "@flora/client-core/contracts";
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

/** The owner whose key material opens the wire, plus the lazy host and clock seams. */
export type V2ThreadReceiveDeps = Readonly<{
  ownerUserUuid: string;
  host: () => Pick<FscpV2Host, "receiveDm"> | null;
  nowUnixSeconds?: () => number;
  senderFacts?: V2ThreadSenderFactsSeam;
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
 * Bind the thread seam to one owner.
 *
 * Only an `fscp2:` wire with readable sender facts reaches the host; every other row is `null`
 * without a host call. The request carries the resolver facts or the solid defaults, and the
 * plaintext normalizer failure stays inside this layer.
 */
export function createV2ThreadReceive(
  deps: V2ThreadReceiveDeps,
): (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null> {
  const nowUnixSeconds = deps.nowUnixSeconds ?? defaultNowUnixSeconds;

  return async (m: MsgMessageDto): Promise<FscpMessagePlaintext | null> => {
    const wire = m.encryptedPayload?.trim();
    if (!wire || !isFscpV2WirePayload(wire)) {
      return null;
    }

    const facts = readV2WireSenderFacts(wire);
    if (facts === null) {
      return null;
    }

    const host = deps.host();
    if (host === null) {
      return null;
    }

    const senderFacts = await readSenderFacts(
      deps.senderFacts,
      deps.ownerUserUuid,
      facts.senderUserUuid,
      facts.senderDeviceUuid,
    );

    const request: FscpV2ReceiveDmRequest = {
      ownerUserUuid: deps.ownerUserUuid,
      wire,
      senderUserUuid: facts.senderUserUuid,
      senderDeviceUuid: facts.senderDeviceUuid,
      senderDeviceStatus: senderFacts.senderDeviceStatus,
      senderEpochCurrent: senderFacts.senderEpochCurrent,
      senderBundleRevisionRetained: true,
      receivedAtUnixSeconds: nowUnixSeconds(),
    };

    const outcome = await createV2Receive(host).receive(request);
    if (outcome.kind !== "opened" && outcome.kind !== "stored") {
      return null;
    }

    try {
      return normalizeFscpMessagePlaintext(outcome.plaintext);
    } catch {
      // A malformed plaintext must not fail the whole thread.
      return null;
    }
  };
}
