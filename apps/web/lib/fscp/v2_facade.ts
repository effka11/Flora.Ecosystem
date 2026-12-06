/**
 * Lazy owner-bound singleton over the wasm FCS-2 (`fscp2:`) facade (`FCS2-5a`, web slice 7).
 *
 * The UI layer opens a durable per-owner v2 store, releases device material, sends and receives
 * DMs, and maps a decrypt failure onto the canonical text. Every key, session and envelope
 * decision stays in Rust behind `@flora/client-core/fscp/v2`; this module only owns the per-owner
 * handle cache, the `persist` follow-ups and the test seam.
 *
 * Chat components stay on the v1 facade until the v2 cutover: nothing here is wired into the
 * messages screens yet, so the send/receive entries below are reached through the facade re-exports.
 */

import {
  fscpV2DecryptErrorText,
  FscpV2FacadeError,
  initFscpV2,
  type FscpV2Facade,
  type FscpV2MaterialSpec,
  type FscpV2MaterialState,
  type FscpV2ReceiveOutcome,
  type FscpV2ReceiveRequest,
  type FscpV2SendAttemptOutcome,
  type FscpV2SendRequest,
  type FscpV2SendRetryAction,
} from "@flora/client-core/fscp/v2";
import { loadFscpWasm, type FscpWasmGlue } from "@flora/client-core/fscp/wasm";
import { FSCP_V2_PRODUCTION_PROFILE_ID } from "./constants";
import { FscpFacadeProfileError } from "./facade_error";
import { normalizeOwnerNorm } from "./legacy_sources";

/**
 * Origin namespace of the sealed v2 (`fscp.v2`) store.
 *
 * A separate namespace from the v1 store (`social.web.v1`): the v2 envelope lives beside the v1
 * copy so a rollback does not touch v2 material and the v2 store never collides with v1 keys.
 */
export const FSCP_V2_PROFILE_ID = FSCP_V2_PRODUCTION_PROFILE_ID;

/** Test seam: replace the wasm loader. Production uses {@link loadFscpWasm}. */
export type FscpV2FacadeHarness = Readonly<{
  loadGlue: () => Promise<FscpWasmGlue>;
}>;

let harness: FscpV2FacadeHarness | null = null;
const facadePromises = new Map<string, Promise<FscpV2Facade>>();

/**
 * Install or remove the test harness and drop every cached handle.
 *
 * Production never calls this: the singleton then loads {@link loadFscpWasm}.
 */
export function setFscpV2FacadeHarnessForTests(next: FscpV2FacadeHarness | null): void {
  harness = next;
  forgetV2Facades();
}

/** Drop the cached per-owner handles; called on logout and account switch. */
export function forgetV2Facades(): void {
  // Best-effort release: a handle whose init is still in flight is freed right after it resolves.
  for (const pending of facadePromises.values()) {
    void pending.then((facade) => facade.free()).catch(() => undefined);
  }
  facadePromises.clear();
}

/**
 * The one durable v2 facade of `ownerUserUuid`, opened on {@link FSCP_V2_PROFILE_ID}.
 *
 * The owner is normalized (`trim().toLowerCase()`) before it keys the cache, so the same account
 * reached with different casing reuses one handle. An empty owner rejects with
 * {@link FscpFacadeProfileError} (`invalid-owner`) instead of opening a store keyed by "".
 */
export function getV2Facade(ownerUserUuid: string): Promise<FscpV2Facade> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) {
    return Promise.reject(
      new FscpFacadeProfileError("invalid-owner", "Не удалось определить аккаунт FSCP."),
    );
  }
  const cached = facadePromises.get(owner);
  if (cached) return cached;

  const created = openV2Facade(owner).catch((error: unknown) => {
    if (facadePromises.get(owner) === created) facadePromises.delete(owner);
    throw error;
  });
  facadePromises.set(owner, created);
  return created;
}

async function openV2Facade(owner: string): Promise<FscpV2Facade> {
  const glue = await (harness?.loadGlue ?? loadFscpWasm)();
  return initFscpV2(glue, { ownerUserUuid: owner, profileId: FSCP_V2_PROFILE_ID });
}

/** Generate (or read) the device material for `spec`, then persist it and return its state. */
export async function ensureV2Material(
  ownerUserUuid: string,
  spec: FscpV2MaterialSpec,
): Promise<FscpV2MaterialState> {
  const facade = await getV2Facade(ownerUserUuid);
  const state = facade.ensureMaterial(spec);
  await facade.persist();
  return state;
}

/**
 * Send one DM and persist the advanced sessions; returns the exact `fscp2:` wire.
 *
 * A failed send throws before `persist`, so the store keeps its previous revision.
 */
export async function sendV2(
  ownerUserUuid: string,
  request: FscpV2SendRequest,
): Promise<string> {
  const facade = await getV2Facade(ownerUserUuid);
  const wire = await facade.sendDm(request);
  await facade.persist();
  return wire;
}

/** Gate, verify and decrypt one inbound DM, then persist the replay/ratchet state. */
export async function receiveV2(
  ownerUserUuid: string,
  request: FscpV2ReceiveRequest,
): Promise<FscpV2ReceiveOutcome> {
  const facade = await getV2Facade(ownerUserUuid);
  const outcome = await facade.receiveDm(request);
  await facade.persist();
  return outcome;
}

/**
 * Report one upload outcome to the kernel policy of `messageUuid` and persist the decision.
 *
 * `regeneratedMessageUuid` is the `messageUuid` a rebuild must use; a `rebuild` decision is then
 * sealed by the follow-up `persist`, so the cleared record and the new state land together. A
 * kernel or store failure propagates: the caller must not read it as a send verdict.
 */
export async function retryPendingSendV2(
  ownerUserUuid: string,
  messageUuid: string,
  outcome: FscpV2SendAttemptOutcome,
  regeneratedMessageUuid: string,
): Promise<FscpV2SendRetryAction> {
  const facade = await getV2Facade(ownerUserUuid);
  const action = await facade.retryPendingSend(messageUuid, outcome, regeneratedMessageUuid);
  await facade.persist();
  return action;
}

/** Persist the current v2 state of `ownerUserUuid` at the next revision. */
export async function persistV2(ownerUserUuid: string): Promise<void> {
  const facade = await getV2Facade(ownerUserUuid);
  await facade.persist();
}

/**
 * Canonical UI text for a v2 decrypt failure, or `null` for any other value.
 *
 * Only a {@link FscpV2FacadeError} with a decrypt-class code (`receive`/`crypto`) maps onto the
 * shared text; a typed flow, a load failure and a non-facade error stay `null` so the caller keeps
 * its own message.
 */
export function v2UiDecryptText(error: unknown): string | null {
  if (!(error instanceof FscpV2FacadeError)) return null;
  return fscpV2DecryptErrorText(error.code);
}
