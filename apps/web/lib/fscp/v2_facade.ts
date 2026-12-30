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

/**
 * One cached per-owner handle and its lifecycle bookkeeping.
 *
 * The slot is created synchronously by {@link getV2Facade} so concurrent callers share one
 * promise. {@link forgetV2Facades} retires a slot: it accepts no new calls, and its wasm handle
 * is freed once the open settled and the last in-flight call finished, so a release can never
 * land under a running wasm call or run twice.
 */
type V2FacadeSlot = {
  readonly owner: string;
  /** Creation order; an opening slot waits only for older retired slots. */
  readonly seq: number;
  readonly promise: Promise<FscpV2Facade>;
  /** Opened handle; `null` until the open settles and after the handle was released. */
  raw: FscpV2Facade | null;
  /** True once the open promise settled (resolved or rejected). */
  openSettled: boolean;
  /** In-flight calls made through the tracked facade. */
  active: number;
  /** Set once the slot left the cache: no new calls, release when idle. */
  retired: boolean;
  /** Resolvers waiting for the handle release in {@link retireAllV2Facades}. */
  drainedWaiters: Array<() => void>;
};

const facadeSlots = new Map<string, V2FacadeSlot>();

/** Creation order of the cache slots; the wait graph below stays strictly acyclic. */
let v2FacadeSeq = 0;

/** Retired slots whose open or in-flight call has not settled yet, so their handles are still live. */
const pendingV2FacadeSlots = new Set<V2FacadeSlot>();

/** Serializes {@link clearV2FacadeStore} calls so a second wipe waits for the first. */
let v2StoreClear = Promise.resolve();

/** Active {@link clearV2FacadeStore} run; new opens wait for it so a wipe cannot race an open. */
let v2StoreClearDepth = 0;
let v2StoreClearWaiters: Array<() => void> = [];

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

/** Bumped by {@link forgetV2Facades}; a rebind settling after the clear is not queued. */
let identityWarningEpoch = 0;

/** Append one warning unless the same `(peer, device, kind)` already sits in the owner queue. */
function recordV2IdentityWarning(
  ownerUserUuid: string,
  warning: FscpV2IdentityWarning,
  epoch: number,
): void {
  if (epoch !== identityWarningEpoch) return;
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

/**
 * Drop the cached per-owner handles and their identity warnings; called on logout and account switch.
 *
 * Release is best-effort and deferred: a handle with an in-flight call stays alive until that
 * call settles and is then freed once; a call made on a dropped handle fails closed with
 * {@link FscpV2FacadeError} (`code: null`).
 */
export function forgetV2Facades(): void {
  const slots = [...facadeSlots.values()];
  facadeSlots.clear();
  identityWarningEpoch += 1;
  identityWarnings.clear();
  for (const slot of slots) retireV2FacadeSlot(slot);
}

/**
 * Drop every cached v2 handle and wipe the durable `fscp.v2` namespace of this origin.
 *
 * Settings account deletion / full local-profile reset calls this together with the v1 profile
 * clear: freeing a handle (`forgetV2Facades`) drops only the in-memory wrapper, so without the
 * namespace clear the sealed v2 document (device material, sessions, replay records, own-send
 * plaintext copies) would survive in IndexedDB after the keys were supposedly deleted. The
 * namespace holds one durable envelope AAD-bound to its owner, like the v1 store. The clear runs
 * through the same test-or-production loader and wasm export the store itself uses; a failure
 * propagates so the reset stays fail-closed.
 *
 * The clear is ordered: it first retires every cached handle and waits for pending opens and
 * in-flight calls to settle and their handles to be freed, so no stale open or persist can land
 * after the namespace was wiped; opens requested while the clear runs wait for it to finish.
 */
export function clearV2FacadeStore(): Promise<void> {
  const run = v2StoreClear.then(runClearV2FacadeStore, runClearV2FacadeStore);
  v2StoreClear = run.then(
    () => undefined,
    () => undefined,
  );
  return run;
}

async function runClearV2FacadeStore(): Promise<void> {
  beginV2StoreClear();
  try {
    await retireAllV2Facades();
    const glue = await (harness?.loadGlue ?? loadFscpWasm)();
    await clearFscpV2Store(glue, FSCP_V2_PROFILE_ID);
  } finally {
    endV2StoreClear();
  }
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
  const cached = facadeSlots.get(owner);
  if (cached) return cached.promise;

  const slot = startV2FacadeSlot(owner);
  facadeSlots.set(owner, slot);
  return slot.promise;
}

/** Create the shared promise of one slot and start its async open. */
function startV2FacadeSlot(owner: string): V2FacadeSlot {
  let resolveFacade!: (facade: FscpV2Facade) => void;
  let rejectFacade!: (error: unknown) => void;
  const promise = new Promise<FscpV2Facade>((resolve, reject) => {
    resolveFacade = resolve;
    rejectFacade = reject;
  });
  const slot: V2FacadeSlot = {
    owner,
    seq: (v2FacadeSeq += 1),
    promise,
    raw: null,
    openSettled: false,
    active: 0,
    retired: false,
    drainedWaiters: [],
  };
  void openSlotV2Facade(slot).then(
    (raw) => {
      slot.openSettled = true;
      if (slot.retired) {
        // The slot was dropped while opening: release the fresh handle at once and fail closed.
        freeV2FacadeHandle(raw);
        notifyV2FacadeDrained(slot);
        rejectFacade(v2FacadeReleasedError());
        return;
      }
      slot.raw = raw;
      resolveFacade(trackV2Facade(slot, raw));
    },
    (error: unknown) => {
      slot.openSettled = true;
      if (facadeSlots.get(owner) === slot) facadeSlots.delete(owner);
      notifyV2FacadeDrained(slot);
      rejectFacade(error);
    },
  );
  return slot;
}

async function openSlotV2Facade(slot: V2FacadeSlot): Promise<FscpV2Facade> {
  await waitForV2StoreClear();
  await waitForRetiredV2Facades(slot);
  if (slot.retired) throw v2FacadeReleasedError();
  return openV2Facade(slot.owner);
}

/**
 * Wait for earlier retired handles of any owner to settle and release before a new open.
 *
 * A retired handle may still hold an in-flight persist; opening (and possibly clearing a foreign
 * envelope) under it would let that persist land after the new handle read the store. Waiting
 * only for older slots (`seq`) keeps the wait graph acyclic when an open is retried across
 * repeated forgets.
 */
async function waitForRetiredV2Facades(except: V2FacadeSlot): Promise<void> {
  for (;;) {
    const pending = [...pendingV2FacadeSlots].filter(
      (candidate) => candidate !== except && candidate.seq < except.seq,
    );
    if (pending.length === 0) return;
    await Promise.all(pending.map(whenV2FacadeReleased));
  }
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

/** A failure thrown by a facade call made after {@link forgetV2Facades} retired the handle. */
function v2FacadeReleasedError(): FscpV2FacadeError {
  return new FscpV2FacadeError("FSCP v2 facade has been released", null);
}

/** Free one wasm handle; a release failure must not break logout or reset. */
function freeV2FacadeHandle(raw: FscpV2Facade): void {
  try {
    raw.free();
  } catch {
    // Best-effort release of a handle that is already gone.
  }
}

/** True once the slot can no longer use a wasm handle: the open settled and the handle is gone. */
function isV2FacadeReleased(slot: V2FacadeSlot): boolean {
  return slot.openSettled && slot.raw === null;
}

/** Retire one slot; an idle slot releases its handle immediately, a busy one after its calls. */
function retireV2FacadeSlot(slot: V2FacadeSlot): void {
  slot.retired = true;
  if (!isV2FacadeReleased(slot)) pendingV2FacadeSlots.add(slot);
  releaseRetiredV2Facade(slot);
}

/** Release the raw handle of a retired slot once the open settled and no call is in flight. */
function releaseRetiredV2Facade(slot: V2FacadeSlot): void {
  if (!slot.retired || !slot.openSettled || slot.active > 0) return;
  const raw = slot.raw;
  if (raw !== null) {
    slot.raw = null;
    freeV2FacadeHandle(raw);
  }
  notifyV2FacadeDrained(slot);
}

/** Wake the clear waiters once the slot's handle is released (or its open failed). */
function notifyV2FacadeDrained(slot: V2FacadeSlot): void {
  if (!isV2FacadeReleased(slot)) return;
  pendingV2FacadeSlots.delete(slot);
  const waiters = slot.drainedWaiters.splice(0);
  for (const wake of waiters) wake();
}

function finishV2FacadeCall(slot: V2FacadeSlot): void {
  slot.active -= 1;
  if (slot.retired && slot.active === 0) releaseRetiredV2Facade(slot);
}

/** Resolves once the slot's handle is released, or immediately when the open already failed. */
function whenV2FacadeReleased(slot: V2FacadeSlot): Promise<void> {
  if (isV2FacadeReleased(slot)) return Promise.resolve();
  return new Promise<void>((resolve) => {
    slot.drainedWaiters.push(() => resolve());
  });
}

/** Drop every cached slot and wait until all retired slots released their handles. */
function retireAllV2Facades(): Promise<void> {
  forgetV2Facades();
  const slots = [...pendingV2FacadeSlots];
  return Promise.all(slots.map(whenV2FacadeReleased)).then(() => undefined);
}

async function waitForV2StoreClear(): Promise<void> {
  while (v2StoreClearDepth > 0) {
    await new Promise<void>((resolve) => {
      v2StoreClearWaiters.push(() => resolve());
    });
  }
}

function beginV2StoreClear(): void {
  v2StoreClearDepth += 1;
}

function endV2StoreClear(): void {
  v2StoreClearDepth -= 1;
  if (v2StoreClearDepth > 0) return;
  const waiters = v2StoreClearWaiters.splice(0);
  for (const wake of waiters) wake();
}

/**
 * Wrap the raw facade so every call is counted and a retired slot never touches a freed handle.
 *
 * A synchronous call is guarded in place; an async call keeps the slot active until its promise
 * settles. The public `free()` retires the slot the same way {@link forgetV2Facades} does.
 */
function trackV2Facade(slot: V2FacadeSlot, raw: FscpV2Facade): FscpV2Facade {
  const syncCall = <T>(call: () => T): T => {
    if (slot.retired) throw v2FacadeReleasedError();
    slot.active += 1;
    try {
      return call();
    } finally {
      finishV2FacadeCall(slot);
    }
  };
  const asyncCall = <T>(call: () => Promise<T>): Promise<T> => {
    if (slot.retired) return Promise.reject(v2FacadeReleasedError());
    slot.active += 1;
    let pending: Promise<T>;
    try {
      pending = call();
    } catch (error) {
      finishV2FacadeCall(slot);
      return Promise.reject(error);
    }
    return pending.then(
      (value) => {
        finishV2FacadeCall(slot);
        return value;
      },
      (error: unknown) => {
        finishV2FacadeCall(slot);
        throw error;
      },
    );
  };
  return {
    isDurable: () => syncCall(() => raw.isDurable()),
    persist: () => asyncCall(() => raw.persist()),
    ensureMaterial: (spec) => syncCall(() => raw.ensureMaterial(spec)),
    deviceBundle: () => syncCall(() => raw.deviceBundle()),
    pendingDeviceBundle: () => syncCall(() => raw.pendingDeviceBundle()),
    activeDeviceBundle: () => syncCall(() => raw.activeDeviceBundle()),
    applyD2dEnvelope: (request) => asyncCall(() => raw.applyD2dEnvelope(request)),
    establishOutbound: (bundle, oneTimePreKeyId) =>
      asyncCall(() => raw.establishOutbound(bundle, oneTimePreKeyId)),
    establishInbound: (request) => asyncCall(() => raw.establishInbound(request)),
    sendDm: (request) => asyncCall(() => raw.sendDm(request)),
    receiveDm: (request) => asyncCall(() => raw.receiveDm(request)),
    receiveDmChecked: (request) => asyncCall(() => raw.receiveDmChecked(request)),
    receiveDmPreview: (request) => asyncCall(() => raw.receiveDmPreview(request)),
    retryPendingSend: (messageUuid, outcome, regeneratedMessageUuid) =>
      asyncCall(() => raw.retryPendingSend(messageUuid, outcome, regeneratedMessageUuid)),
    approveDevice: (request) => syncCall(() => raw.approveDevice(request)),
    signDeviceProof: (method, pathAndQuery) =>
      syncCall(() => raw.signDeviceProof(method, pathAndQuery)),
    prepareD2dTarget: (request) => asyncCall(() => raw.prepareD2dTarget(request)),
    sendD2dRecovery: (request) => asyncCall(() => raw.sendD2dRecovery(request)),
    setTransport: (handler) => syncCall(() => raw.setTransport(handler)),
    bootstrapEpoch: (request) => asyncCall(() => raw.bootstrapEpoch(request)),
    discardPendingBootstrap: () => asyncCall(() => raw.discardPendingBootstrap()),
    restoreKeyBackup: (request) => asyncCall(() => raw.restoreKeyBackup(request)),
    rotateKeyBackupPassphrase: (request) =>
      asyncCall(() => raw.rotateKeyBackupPassphrase(request)),
    ownPlaintext: (messageUuid) => asyncCall(() => raw.ownPlaintext(messageUuid)),
    ownPlaintextForWire: (wire) => asyncCall(() => raw.ownPlaintextForWire(wire)),
    free: () => {
      if (facadeSlots.get(slot.owner) === slot) facadeSlots.delete(slot.owner);
      retireV2FacadeSlot(slot);
    },
  };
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
  const warningEpoch = identityWarningEpoch;
  let checked: FscpV2CheckedReceiveOutcome;
  try {
    checked = await facade.receiveDmChecked(request);
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind
    ) {
      recordV2IdentityWarning(
        ownerUserUuid,
        {
          peerUserUuid: request.senderUserUuid,
          senderDeviceUuid: request.senderDeviceUuid,
          kind: "rebind",
        },
        warningEpoch,
      );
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
