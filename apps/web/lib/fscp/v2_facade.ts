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
  clearFscpV2Store,
  fscpV2DecryptErrorText,
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  initFscpV2,
  type FscpV2CheckedReceiveOutcome,
  type FscpV2Facade,
  type FscpV2MaterialSpec,
  type FscpV2MaterialState,
  type FscpV2ReceiveOutcome,
  type FscpV2ReceiveRequest,
  type FscpV2SendAttemptOutcome,
  type FscpV2SendRequest,
  type FscpV2SendRetryAction,
} from "@flora/client-core/fscp/v2";
export type { FscpV2ApproveDeviceRequestDto } from "@flora/client-core/fscp/v2";
import { loadFscpWasm, type FscpWasmGlue } from "@flora/client-core/fscp/wasm";
import { FSCP_V2_PRODUCTION_PROFILE_ID } from "./constants";
import { FscpFacadeProfileError } from "./facade_error";
import { normalizeOwnerNorm } from "./legacy_sources";
import { emitV2IdentityWarning } from "./v2_identity_warning_events";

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
 * Out-of-band sender-identity notice of one checked v2 receive (D54).
 *
 * `firstContact` means the store held no identity anchor for the sender account and the UI may
 * warn once; `rebind` means the sender bundle named a different account identity than the stored
 * anchor, so the receive failed with `senderIdentityRebind` and nothing was decrypted.
 */
export type FscpV2IdentityWarning = Readonly<{
  /** Account the sender bundle named. */
  peerUserUuid: string;
  /** Device of the sender bundle. */
  senderDeviceUuid: string;
  /** Which identity check produced the notice. */
  kind: "firstContact" | "rebind";
}>;

/** Oldest warnings are dropped once one owner queue holds this many distinct entries. */
const IDENTITY_WARNING_CAP = 100;

/** Owner-normalized identity warnings recorded by {@link receiveV2}. */
const identityWarnings = new Map<string, FscpV2IdentityWarning[]>();

/** Append one warning unless the same `(peer, device, kind)` already sits in the owner queue. */
function recordV2IdentityWarning(ownerUserUuid: string, warning: FscpV2IdentityWarning): void {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  let queue = identityWarnings.get(owner);
  if (queue === undefined) {
    queue = [];
    identityWarnings.set(owner, queue);
  }
  const duplicate = queue.some(
    (queued) =>
      queued.peerUserUuid === warning.peerUserUuid &&
      queued.senderDeviceUuid === warning.senderDeviceUuid &&
      queued.kind === warning.kind,
  );
  if (duplicate) return;
  queue.push(warning);
  emitV2IdentityWarning(owner, warning);
  if (queue.length > IDENTITY_WARNING_CAP) queue.shift();
}

/**
 * Take the identity warnings recorded for `ownerUserUuid` and clear them.
 *
 * The queue is process-local and owner-scoped (`trim().toLowerCase()`): the UI drains it next to
 * the receive that filled it. A blank owner has no queue and returns `[]`.
 */
export function drainV2IdentityWarnings(ownerUserUuid: string): FscpV2IdentityWarning[] {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return [];
  const queue = identityWarnings.get(owner);
  if (queue === undefined) return [];
  identityWarnings.delete(owner);
  return queue;
}

/**
 * Install or remove the test harness and drop every cached handle.
 *
 * Production never calls this: the singleton then loads {@link loadFscpWasm}.
 */
export function setFscpV2FacadeHarnessForTests(next: FscpV2FacadeHarness | null): void {
  harness = next;
  forgetV2Facades();
}

/** Drop the cached per-owner handles and their identity warnings; called on logout and account switch. */
export function forgetV2Facades(): void {
  // Best-effort release: a handle whose init is still in flight is freed right after it resolves.
  for (const pending of facadePromises.values()) {
    void pending.then((facade) => facade.free()).catch(() => undefined);
  }
  facadePromises.clear();
  identityWarnings.clear();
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
  const options = { ownerUserUuid: owner, profileId: FSCP_V2_PROFILE_ID };
  try {
    return await initFscpV2(glue, options);
  } catch (error) {
    if (!(error instanceof FscpV2FacadeError) || error.code !== FSCP_V2_FACADE_ERROR_CODES.store) {
      throw error;
    }
    // The origin namespace holds one durable v2 envelope, AAD-bound to its owner. After an
    // account switch the new account cannot read the previous one's document; drop it and open
    // an empty store (v1 `loadStoredProfile` resets its namespace the same way). A failed clear
    // (for example IndexedDB unavailable) propagates unchanged, so opening stays fail-closed.
    await clearFscpV2Store(glue, FSCP_V2_PROFILE_ID);
    return await initFscpV2(glue, options);
  }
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

/**
 * Gate, verify and decrypt one inbound DM with the D54 identity check, then persist the
 * replay/ratchet state.
 *
 * The public answer stays the plain receive outcome. Only a `senderIdentityRebind` failure is
 * queued as a `rebind` warning for {@link drainV2IdentityWarnings} and rethrown unchanged, so the
 * caller keeps the typed code-11 flow; a `firstContact` verdict is not warned about.
 */
export async function receiveV2(
  ownerUserUuid: string,
  request: FscpV2ReceiveRequest,
): Promise<FscpV2ReceiveOutcome> {
  const facade = await getV2Facade(ownerUserUuid);
  let checked: FscpV2CheckedReceiveOutcome;
  try {
    checked = await facade.receiveDmChecked(request);
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind
    ) {
      recordV2IdentityWarning(ownerUserUuid, {
        peerUserUuid: request.senderUserUuid,
        senderDeviceUuid: request.senderDeviceUuid,
        kind: "rebind",
      });
    }
    throw error;
  }
  await facade.persist();
  return { outcome: checked.outcome, plaintextJson: checked.plaintextJson };
}

/**
 * Decrypt one inbound DM as a read-only preview: never persists and never queues identity warnings.
 *
 * The preview path routes through `receive_dm_preview`, so no replay, session or TOFU identity
 * anchor is written; the rendered thread read is the single durable accept. Errors — including a
 * `senderIdentityRebind` — propagate unchanged and nothing is queued.
 */
export async function receiveV2Preview(
  ownerUserUuid: string,
  request: FscpV2ReceiveRequest,
): Promise<FscpV2ReceiveOutcome> {
  const facade = await getV2Facade(ownerUserUuid);
  const preview = await facade.receiveDmPreview(request);
  return { outcome: preview.outcome, plaintextJson: preview.plaintextJson };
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
