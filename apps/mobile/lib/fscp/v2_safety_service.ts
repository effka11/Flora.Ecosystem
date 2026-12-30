/**
 * Owner-scoped composition of the v2 safety-number layers (`FCS2-5b`, mobile slice 138a).
 *
 * One service combines the portable identity readers, `createV2SafetyNumber` and the injected
 * safety-state store: it turns a peer `fscp2:` wire plus the own active device bundle into a
 * derived number, persists the resulting state per owner and conversation, and marks a stored
 * state verified. The host is the only network seam and the storage port is the only persistence
 * seam; this layer adds no UI, caching, retries, logging or timers.
 *
 * The four expected guards resolve as `unavailable`: blank params before any host call, an
 * unreadable peer wire, an unreadable own bundle and a missing stored state on `markVerified`.
 * Host, storage-write and clock failures propagate unchanged.
 */

import {
  readV2DeviceBundleIdentity,
  readV2WireSenderIdentity,
} from "@flora/client-core/fscp";

import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2SafetyNumber,
  markV2SafetyVerified,
  type V2SafetyVerifiedState,
} from "./v2_safety_number";
import {
  createV2SafetyStateStore,
  type V2SafetyStateStorage,
  type V2SafetyStoredState,
} from "./v2_safety_state";

/** One derivation verdict, or the guard that stopped it before any side effect. */
export type V2SafetyServiceOutcome =
  | Readonly<{
      kind: "derived";
      safetyNumber: string;
      status: "new" | "unchanged" | "changed";
      verified: boolean;
      keyChanged: boolean;
    }>
  | Readonly<{
      kind: "unavailable";
      reason: "params" | "peer-identity" | "own-identity";
    }>;

/** The verified state, or the guard that stopped the mark. */
export type V2SafetyVerifyOutcome =
  | Readonly<{ kind: "verified"; state: V2SafetyVerifiedState }>
  | Readonly<{ kind: "unavailable"; reason: "params" | "no-state" }>;

/**
 * Bind the service to one host and one owner.
 *
 * The store is built once from the injected port. `derive` trims both params, reads the peer
 * identity from the wire, reads the own identity from the active bundle, compares against the
 * stored state and saves the fresh state. `markVerified` flips only the verified flag of a stored
 * state and saves it with a fresh timestamp. `load` exposes the stored state as is. Nothing is
 * cached, so every call observes the current host and storage.
 */
export function createV2SafetyService(
  host: Pick<FscpV2Host, "deviceBundles" | "safetyNumber">,
  deps: Readonly<{
    ownerUserUuid: string;
    storage: V2SafetyStateStorage;
    nowIso?: () => string;
  }>,
): {
  derive(
    params: Readonly<{ conversationUuid: string; peerWire: string }>,
  ): Promise<V2SafetyServiceOutcome>;
  load(conversationUuid: string): Promise<V2SafetyStoredState | null>;
  markVerified(conversationUuid: string): Promise<V2SafetyVerifyOutcome>;
} {
  const store = createV2SafetyStateStore({ storage: deps.storage });
  const nowIso = deps.nowIso ?? (() => new Date().toISOString());

  const derive = async (
    params: Readonly<{ conversationUuid: string; peerWire: string }>,
  ): Promise<V2SafetyServiceOutcome> => {
    const conversationUuid = params.conversationUuid.trim();
    const peerWire = params.peerWire.trim();
    if (conversationUuid.length === 0 || peerWire.length === 0) {
      return { kind: "unavailable", reason: "params" };
    }

    const peer = readV2WireSenderIdentity(peerWire);
    if (peer === null) {
      return { kind: "unavailable", reason: "peer-identity" };
    }

    const bundles = await host.deviceBundles(deps.ownerUserUuid);
    const own = readV2DeviceBundleIdentity(bundles.activeBundle);
    if (own === null) {
      return { kind: "unavailable", reason: "own-identity" };
    }

    const previous = (await store.load(deps.ownerUserUuid, conversationUuid))?.state ?? null;
    const outcome = await createV2SafetyNumber(host).derive(
      { conversationUuid, first: own, second: peer },
      previous,
    );
    await store.save(deps.ownerUserUuid, conversationUuid, {
      state: outcome.state,
      updatedAt: nowIso(),
    });

    return {
      kind: "derived",
      safetyNumber: outcome.safetyNumber,
      status: outcome.status,
      verified: outcome.verified,
      keyChanged: outcome.keyChanged,
    };
  };

  const load = async (conversationUuid: string): Promise<V2SafetyStoredState | null> => {
    const conversation = conversationUuid.trim();
    if (conversation.length === 0) {
      return null;
    }
    return store.load(deps.ownerUserUuid, conversation);
  };

  const markVerified = async (conversationUuid: string): Promise<V2SafetyVerifyOutcome> => {
    const conversation = conversationUuid.trim();
    if (conversation.length === 0) {
      return { kind: "unavailable", reason: "params" };
    }

    const stored = await store.load(deps.ownerUserUuid, conversation);
    if (stored === null) {
      return { kind: "unavailable", reason: "no-state" };
    }

    const next = markV2SafetyVerified(stored.state);
    await store.save(deps.ownerUserUuid, conversation, { state: next, updatedAt: nowIso() });
    return { kind: "verified", state: next };
  };

  return { derive, load, markVerified };
}
