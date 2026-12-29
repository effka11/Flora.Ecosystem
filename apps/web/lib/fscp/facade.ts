/**
 * Lazy singleton of the wasm FSCP facade for chat (`P6-3a` / `W2c1b-security`).
 *
 * The chat builds and opens FSCP wires here instead of the TypeScript crypto: key material stays in
 * the Rust facade behind its sealed store (`WebFscpKeyStorage`, keyed by {@link FSCP_PROFILE_ID}),
 * and this module is the only place that talks to it.
 *
 * Profile source of truth for this wave. The legacy TypeScript vault is only the migration source:
 * `ensureFacadeProfile` copies its record into the sealed facade store when the store is empty and
 * keeps the stored profile afterwards, so a record restored by the wasm resolve/sync entries is
 * never overwritten with stale vault keys. The sealed store is the source of truth once it holds a
 * profile, and only the call that performed the vault→store migration hands the record to
 * `importSessionState` for the pinned read. A profile that only the sealed store holds (a device
 * restored by the wasm facade) is read through `openDmEnvelopeUnpinned`, with the expected sender
 * pair checked on the authenticated envelope before any plaintext leaves this module.
 *
 * Reads: rendered thread messages use the pinned `openDmEnvelope` (an unexpected sender fails with
 * `senderMismatch`). `openPreviewEnvelope` deliberately uses the unpinned v1 entry and, for `fscp2:`
 * wires, the read-only v2 preview decrypt that never anchors or consumes replay; it exists for the
 * chat-list preview only, and the rendered thread read stays the single durable v2 accept. Group
 * rows use `openGroupWire` and the chat-list organizer uses
 * `buildOrganizerWire`/`openOrganizerWire`; the TS group and organizer crypto is not called by the
 * chat any more.
 */

import {
  FSCP_WIRE_PREFIX_V2,
  normalizeFscpMessagePlaintext,
  readV2WireSenderFacts,
} from "@flora/client-core/fscp";
import {
  FSCP_FACADE_ERROR_CODES,
  FscpFacadeError,
  initFscpFacade,
  type FscpBootstrapProjection,
  type FscpEnsureKeyBackupParams,
  type FscpEnsureKeyBackupResult,
  type FscpFacade,
  type FscpGroupRecipientRef,
  type FscpMessagePayload,
  type FscpOpenedPlaintext,
  type FscpOrganizerOpenedState,
  type FscpOrganizerState,
  type FscpProfileSummary,
  type FscpResolveMaterialParams,
  type FscpSessionState,
  type FscpSyncOnLoginParams,
  type FscpSyncOnLoginResult,
  type SafetyNumberV2Params,
} from "@flora/client-core/fscp/wasm";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";
import type { FscpV2SenderDeviceStatus } from "@flora/client-core/fscp/v2";

/**
 * Pure helpers and types non-chat consumers share with the chat.
 *
 * The facade is the only FSCP entry of a non-chat production file, so the portable pieces live
 * here too: no key material crosses these exports, and the helpers are the frozen `@flora/fscp`
 * implementations re-exported unchanged.
 */
export {
  FSCP_BOOTSTRAP_DEVICE_UUID,
  apiGetUserE2ePublicKey,
  clearProvenAccountPassword,
  dmConversationUuid,
  formatSafetyNumberGroups,
  fromBase64Url,
  isFscpGroupWirePayload,
  isFscpWirePayload,
  stashProvenAccountPassword,
  takeProvenAccountPassword,
  toBase64Url,
} from "@flora/client-core/fscp";
export type {
  FscpBootstrapStatus,
  FscpImageBlock,
  FscpMessageBlock,
  FscpMessagePlaintext,
  FscpMessageReplyRef,
  FscpTextBlock,
  FscpTransportFailureClass,
  FscpVideoBlock,
  FscpVoiceBlock,
} from "@flora/client-core/fscp";
export type {
  FscpBootstrapProjection,
  FscpGroupRecipientRef,
  FscpMessagePayload,
  FscpOrganizerState,
  SafetyNumberV2Identity,
  SafetyNumberV2Params,
} from "@flora/client-core/fscp/wasm";
import { FSCP_BOOTSTRAP_KEY_EPOCH_ID, FSCP_PRODUCTION_PROFILE_ID } from "./constants";
import type {
  FscpMediaEncryption,
  FscpMessageBlock,
  FscpMessageReplyRef,
} from "@flora/client-core/fscp";
import { FscpFacadeProfileError } from "./facade_error";
import { normalizeOwnerNorm } from "./legacy_sources";
import { readStoredProfileRecordJson } from "./storage";
import { createWebFscpTransport } from "./transport";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import { getV2Facade, receiveV2, receiveV2Preview } from "./v2_facade";
import {
  captureV2HistoryBackupPlaintext,
  lookupV2HistoryBackupPlaintext,
} from "./v2_history_backup";
import { resolveV2SenderFacts, type V2SenderFacts } from "./v2_sender_facts";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2OwnPlaintext,
  type FscpV2ReceiveOutcome,
  type FscpV2ReceiveRequest,
} from "@flora/client-core/fscp/v2";

/**
 * Profile failure re-exported for the importers that still reach it through the facade entry.
 *
 * The class itself lives in `./facade_error`, so the v2 modules can use it without importing this
 * module; the re-export keeps `@/lib/fscp/facade` the stable public surface.
 */
export { FscpFacadeProfileError } from "./facade_error";

/**
 * Configure the libsodium loader for the portable TS codecs (media stream, history KDF).
 *
 * Re-exported here so existing callers keep reaching it through the facade entry.
 */
export { ensureFscpSodium } from "./sodium";

/** v2 cache resets owned by the v2 modules but reached through this single entry by non-chat code. */
export { clearV2FacadeStore, forgetV2Facades } from "./v2_facade";
export { forgetV2SendSessions } from "./v2_send";

/**
 * Read-only check for stored v2 device material of one account.
 *
 * The probe never creates or mutates the v2 store: only the facade's
 * `missingDeviceMaterial` refusal means "absent"; every other failure propagates so the caller
 * can fail open. Chat uses it to allow the v2 send path on an `fcs2` server, where the v1
 * key-backup route no longer exists and the v1 facade can never become ready.
 */
export async function hasStoredV2Material(ownerUserUuid: string): Promise<boolean> {
  try {
    const facade = await getV2Facade(ownerUserUuid);
    facade.deviceBundle();
    return true;
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial
    ) {
      return false;
    }
    throw error;
  }
}

/**
 * Media helpers of the single non-chat entry.
 *
 * The stream opener owns no TypeScript FSCP crypto: it decodes through the package
 * implementation, so a non-chat file reaches it here instead of importing
 * `@flora/client-core/fscp` directly.
 */
export { openFscpMediaStreamV2 } from "@flora/client-core/fscp";
export type { FscpMediaEncryption, FscpMediaStreamEncryptionV2 } from "@flora/client-core/fscp";

/**
 * Origin namespace of the sealed facade store.
 *
 * Same production namespace as the legacy migration (`social.web.v1`,
 * `legacy_state_migration.md` §2.1): the facade store and the production envelope must agree, or
 * the migrated profile would land in a namespace chat never reads. The namespace is per origin,
 * never per implementation, so a same-origin cutover does not change it.
 */
export const FSCP_PROFILE_ID = FSCP_PRODUCTION_PROFILE_ID;

/** The facade profile of one account, ready for store-backed and pinned calls. */
export type FscpFacadeProfile = Readonly<{
  /** Normalised account id (`userUuid.trim().toLowerCase()`). */
  ownerUserUuid: string;
  /**
   * Serialized `FscpProfileRecord` produced by this call's vault→store migration, or `null`.
   *
   * Only the migration session may import it (`importSessionState`); once the sealed store holds
   * a profile it is the source of truth and the legacy vault record may be stale after a wasm
   * restore. A store-backed profile reports `null` and the pinned read falls back to
   * `openDmEnvelopeUnpinned` with a post-decrypt sender pin.
   */
  recordJson: string | null;
  /** Public projection of the sealed profile; contains no private key. */
  summary: FscpProfileSummary;
  /** Whether this call copied the TS vault record into the facade store. */
  migrated: boolean;
}>;

/**
 * Optional receive context of an `fscp2:` thread wire.
 *
 * The durable v2 store gates a fresh wire on the registry verdict of the sender device: its
 * status, whether its epoch is current and whether its `bundleRevision` is inside the retained
 * window. Absent `senderDeviceStatus`/`senderEpochCurrent` are resolved from the sender's
 * active-device registry (`./v2_sender_facts`): a device missing from the active list yields
 * `"unknown"`/`false` (a fresh wire is refused, an exact replay still opens), and an unavailable
 * registry fails open to `"active"`/`true` because the accepting server already checked them.
 * Absent `senderBundleRevisionRetained` falls back to `true`: the server is the only party that
 * can see the eviction, and a stored exact replay passes the gate before this flag is read.
 * Absent `receivedAtUnixSeconds` falls back to the current Unix time.
 */
export type OpenThreadEnvelopeV2Context = Readonly<{
  /** Registry status of the sender device; defaults to the sender registry answer. */
  senderDeviceStatus?: FscpV2SenderDeviceStatus;
  /** Whether the sender epoch is its current primary epoch; defaults to the sender registry answer. */
  senderEpochCurrent?: boolean;
  /** Whether the sender `bundleRevision` is stored or inside the retained window; defaults to `true`. */
  senderBundleRevisionRetained?: boolean;
  /** Local acceptance time recorded on the stored replay result. */
  receivedAtUnixSeconds?: number;
}>;

/**
 * Receive context of an `fscp2:` preview wire.
 *
 * A preview row has no signed sender pin, so the caller names the expected sender pair it derives
 * from the row; both ids must equal the wire's authenticated sender or the preview fails with
 * `senderMismatch`. The four optional fields behave as in {@link OpenThreadEnvelopeV2Context}.
 */
export type OpenPreviewEnvelopeV2Context = OpenThreadEnvelopeV2Context &
  Readonly<{
    /** Expected sender user: the wire must name the same sender. */
    senderUserUuid: string;
    /** Expected sender device: the wire must name the same device. */
    senderDeviceUuid: string;
  }>;

/** Parameters of {@link openThreadEnvelope}; the sender pins are required. */
export type OpenThreadEnvelopeParams = Readonly<{
  /** Authenticated viewer and owner of the facade profile. */
  ownerUserUuid: string;
  /** `fscp1:` or `fscp2:` wire of one rendered thread message. */
  wire: string;
  /** Sender the caller pinned: the peer for an inbound row, the viewer for a self-copy row. */
  expectedSenderUserUuid: string;
  /** Sender device the caller pinned (`FSCP_BOOTSTRAP_DEVICE_UUID` for v1 wires). */
  expectedSenderDeviceUuid: string;
  /** Read pre-signing archives; defaults to `false` (downgrade protection). */
  allowUnsignedLegacy?: boolean;
  /** Registry verdict and acceptance time of an `fscp2:` wire; absent fields take the defaults. */
  v2?: OpenThreadEnvelopeV2Context;
  /**
   * Message id of an own `fscp2:` row, so the read can use the locally persisted plaintext.
   *
   * Only the owner's own sends need it: their wire carries no recipient entry for the sender
   * (`fscp_v2.md` §6.3). An inbound row leaves it out and opens the wire through the store.
   */
  messageUuid?: string;
}>;

/** Test seam: replace the wasm loader and the legacy profile reader. */
export type FscpFacadeHarness = Readonly<{
  loadFacade: () => Promise<FscpFacade>;
  readRecordJson: (ownerUserUuid: string) => Promise<string | null>;
}>;

type SessionStateEntry = Readonly<{ recordJson: string; state: FscpSessionState }>;

let harness: FscpFacadeHarness | null = null;
let facadePromise: Promise<FscpFacade> | null = null;
const profilePromises = new Map<string, Promise<FscpFacadeProfile>>();
const sessionStates = new Map<string, SessionStateEntry>();

/**
 * Install or remove the test harness and drop every cache.
 *
 * Production never calls this: the singleton then uses `initFscpFacade` and the sealed vault.
 */
export function setFscpFacadeHarnessForTests(next: FscpFacadeHarness | null): void {
  harness = next;
  facadePromise = null;
  clearFacadeCaches();
}

/** Drop cached profiles and imported session states; called on logout and account switch. */
export function forgetFacadeProfiles(): void {
  clearFacadeCaches();
}

/**
 * Drop the sealed facade profile of one account together with its cached handles.
 *
 * Settings calls this together with the vault wipe; otherwise the sealed copy would outlive the
 * keys the user asked to delete. A foreign or corrupt document is left alone: it is not this
 * account's copy, and the next load of its owner clears or replaces it.
 */
export async function clearFacadeProfile(ownerUserUuid: string): Promise<void> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  const facade = await getFscpFacade();
  forgetFacadeProfiles();
  try {
    await facade.profileClear({ ownerUserUuid: owner, profileId: FSCP_PROFILE_ID });
  } catch (error) {
    if (
      !(error instanceof FscpFacadeError) ||
      error.code !== FSCP_FACADE_ERROR_CODES.foreignSealedState
    ) {
      throw error;
    }
  }
}

/**
 * Drop every sealed facade profile of this origin; used by the full device reset.
 *
 * This is the v1 store only; the durable v2 namespace is cleared by `clearV2FacadeStore`, and
 * `resetFscpLocalProfile` runs both.
 */
export async function clearFacadeProfiles(): Promise<void> {
  const facade = await getFscpFacade();
  forgetFacadeProfiles();
  await facade.profileClearAll({ profileId: FSCP_PROFILE_ID });
}

/**
 * Load the facade profile before a wasm resolve/sync entry, tolerating a device with no profile.
 *
 * A device that never held E2E keys answers `missing-profile`; the wasm entry then creates a new
 * identity or restores from the account backup. Any other failure (an unreadable store, a foreign
 * document the loader cannot clear, a wasm init fault) is a real fault and propagates.
 */
export async function ensureFacadeReady(ownerUserUuid: string): Promise<void> {
  try {
    await ensureFacadeProfile(ownerUserUuid);
  } catch (error) {
    if (error instanceof FscpFacadeProfileError && error.code === "missing-profile") return;
    throw error;
  }
}

/** Parameters of {@link resolveMaterial}. */
export type FacadeResolveMaterialParams = Readonly<{
  /** Authenticated account whose stored material is resolved. */
  ownerUserUuid: string;
  /** Account password, when the caller holds one; absent means "cannot restore yet". */
  accountPassword?: string;
}>;

/**
 * Resolve the device material inside Rust and return the public projection.
 *
 * The legacy record is migrated first so a device that still holds it resolves from the same
 * sealed store every later entry reads; after the call the cached profile and imported session
 * states are dropped, because a restore may have replaced the stored record.
 */
export async function resolveMaterial(
  params: FacadeResolveMaterialParams,
): Promise<FscpBootstrapProjection> {
  await ensureFacadeReady(params.ownerUserUuid);
  const facade = await getFscpFacade();
  const projection = await facade.resolveMaterial({
    ownerUserUuid: params.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    ...(params.accountPassword !== undefined ? { accountPassword: params.accountPassword } : {}),
  } satisfies FscpResolveMaterialParams);
  forgetFacadeProfiles();
  return projection;
}

/** Options of {@link syncOnLogin}. */
export type FacadeSyncOnLoginOptions = Readonly<{
  /** `true` only where the password was just proven current (login / registration). */
  authoritativeOverwrite?: boolean;
}>;

/**
 * Resolve the device material, then heal or create the server password backup inside Rust.
 *
 * Same migration-before and forget-after ordering as {@link resolveMaterial}: a restore changes
 * the stored record and the next import must read the restored one, not a pre-restore handle.
 */
export async function syncOnLogin(
  ownerUserUuid: string,
  accountPassword?: string,
  options: FacadeSyncOnLoginOptions = {},
): Promise<FscpSyncOnLoginResult> {
  await ensureFacadeReady(ownerUserUuid);
  const facade = await getFscpFacade();
  const result = await facade.syncOnLogin({
    ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    ...(accountPassword !== undefined ? { accountPassword } : {}),
    ...(options.authoritativeOverwrite !== undefined
      ? { authoritativeOverwrite: options.authoritativeOverwrite }
      : {}),
  } satisfies FscpSyncOnLoginParams);
  forgetFacadeProfiles();
  return result;
}

/** Options of {@link ensureKeyBackup}. */
export type FacadeEnsureKeyBackupOptions = Readonly<{
  /** Pass `true` only where the password was just proven current (explicit settings action). */
  authoritativeOverwrite?: boolean;
}>;

/**
 * Create or heal the server password backup from the stored profile; Rust reads the material.
 *
 * No record changes hands, so the profile caches stay warm. A device without stored keys fails
 * with the facade's `profileNotStored` instead of building anything in JavaScript.
 */
export async function ensureKeyBackup(
  ownerUserUuid: string,
  accountPassword?: string,
  options: FacadeEnsureKeyBackupOptions = {},
): Promise<FscpEnsureKeyBackupResult> {
  await ensureFacadeReady(ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.ensureKeyBackup({
    ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    ...(accountPassword !== undefined ? { accountPassword } : {}),
    ...(options.authoritativeOverwrite !== undefined
      ? { authoritativeOverwrite: options.authoritativeOverwrite }
      : {}),
  } satisfies FscpEnsureKeyBackupParams);
}

function clearFacadeCaches(): void {
  for (const entry of sessionStates.values()) entry.state.free();
  sessionStates.clear();
  profilePromises.clear();
}

/** The one facade of this page, with the host transport installed exactly once. */
export function getFscpFacade(): Promise<FscpFacade> {
  if (facadePromise === null) {
    const created = (async () => {
      const facade = await (harness?.loadFacade ?? initFscpFacade)();
      facade.setTransport(createWebFscpTransport(undefined, { deviceUuid: getOrCreateV2DeviceUuid }));
      return facade;
    })();
    facadePromise = created;
    void created.catch(() => {
      if (facadePromise === created) facadePromise = null;
    });
  }
  return facadePromise;
}

/**
 * Load the facade profile of one account, migrating the legacy TS record on first use.
 *
 * The migration runs only when `profileLoad` answers `null`; a profile that the facade store
 * already holds is left alone (the TS record is still read for the pinned session state). When the
 * TS record is missing as well, this rejects with {@link FscpFacadeProfileError} — chat never
 * falls back to TS crypto.
 */
export function ensureFacadeProfile(ownerUserUuid: string): Promise<FscpFacadeProfile> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) {
    return Promise.reject(
      new FscpFacadeProfileError("invalid-owner", "Не удалось определить аккаунт FSCP."),
    );
  }
  const cached = profilePromises.get(owner);
  if (cached) return cached;

  const created = loadOrMigrateProfile(owner).catch((error: unknown) => {
    if (profilePromises.get(owner) === created) profilePromises.delete(owner);
    throw error;
  });
  profilePromises.set(owner, created);
  return created;
}

async function loadOrMigrateProfile(owner: string): Promise<FscpFacadeProfile> {
  const facade = await getFscpFacade();
  const ref = { ownerUserUuid: owner, profileId: FSCP_PROFILE_ID };
  const legacyRecordJson = await readProfileRecordJson(owner);
  const stored = await loadStoredProfile(facade, owner);
  // The sealed store wins once it holds a profile: the wasm resolve/sync writes a restored record
  // there, and the legacy vault record may be stale or even absent. Only the migration below hands
  // a record back, so `importSessionState` never imports stale keys.
  let summary = stored;
  let recordJson: string | null = null;
  if (summary === null && legacyRecordJson !== null) {
    await facade.profilePersist({ ...ref, recordJson: legacyRecordJson });
    summary = await facade.profileLoad(ref);
    recordJson = legacyRecordJson;
  }
  if (summary === null) {
    throw new FscpFacadeProfileError(
      "missing-profile",
      "Профиль FSCP не найден на этом устройстве: разблокируйте ключи и повторите.",
    );
  }
  const staleState = sessionStates.get(owner);
  if (staleState && staleState.recordJson !== recordJson) {
    staleState.state.free();
    sessionStates.delete(owner);
  }
  return { ownerUserUuid: owner, recordJson, summary, migrated: recordJson !== null };
}

async function readProfileRecordJson(owner: string): Promise<string | null> {
  return (harness?.readRecordJson ?? readStoredProfileRecordJson)(owner);
}

/**
 * Read the sealed profile of `owner`, clearing a document that belongs to another account.
 *
 * The origin namespace is fixed (`social.web.v1`, `client_state_envelope.md` §4), so after an
 * account switch the stored envelope is AAD-bound to the previous owner and this owner cannot read
 * it. The profile record is never exported back, so the document is dropped and the vault record is
 * migrated again; the previous account keeps its own copy in the per-owner legacy vault.
 *
 * `foreignSealedState` also covers an unreadable or corrupt document (`fscp_facade.rs` maps
 * `Unreadable | Corrupt` onto the same code). Clearing is safe in both cases: the namespace holds
 * one derived copy per origin and the per-owner vault stays the source of truth, so the current
 * account re-migrates immediately and a previous account re-migrates on its next login.
 */
async function loadStoredProfile(
  facade: FscpFacade,
  owner: string,
): Promise<FscpProfileSummary | null> {
  try {
    return await facade.profileLoad({ ownerUserUuid: owner, profileId: FSCP_PROFILE_ID });
  } catch (error) {
    if (error instanceof FscpFacadeError && error.code === FSCP_FACADE_ERROR_CODES.foreignSealedState) {
      await facade.profileClearAll({ profileId: FSCP_PROFILE_ID });
      return null;
    }
    throw error;
  }
}

/**
 * Import (or reuse) the pinned-read session state of one migration session.
 *
 * Only called when this profile load performed the vault→store migration and therefore owns a
 * record the store itself does not export back. The import and the cache write happen in one tick,
 * so a logout that clears the caches cannot interleave and resurrect a stale handle.
 */
function getSessionState(
  profile: FscpFacadeProfile,
  recordJson: string,
  facade: FscpFacade,
): FscpSessionState {
  const key = profile.ownerUserUuid;
  const cached = sessionStates.get(key);
  if (cached && cached.recordJson === recordJson) return cached.state;

  const state = facade.importSessionState(recordJson);
  const previous = sessionStates.get(key);
  if (previous && previous.recordJson !== recordJson) previous.state.free();
  sessionStates.set(key, { recordJson, state });
  return state;
}

/** Parameters of {@link buildDmWire}. */
export type FacadeBuildDmWireParams = Readonly<{
  /** Authenticated sender and owner of the facade profile. */
  ownerUserUuid: string;
  receiverUserUuid: string;
  /** Receiver's published X25519 agreement public key (unpadded base64url). */
  receiverAgreementPublicKeyBase64Url: string;
  /** One text block; exactly one of `messageBody` and `messagePayload` must be set. */
  messageBody?: string;
  /** Raw plaintext object (blocks, reply, media); the frozen v1 shape stays caller-owned. */
  messagePayload?: FscpMessagePayload;
  messageUuid: string;
  messageKeyId: string;
  /** RFC3339 UTC timestamp; the facade reads no ambient clock. */
  createdAt: string;
}>;

/** Build one signed v1 DM wire from the stored facade profile. */
export async function buildDmWire(params: FacadeBuildDmWireParams): Promise<string> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.buildDmWire({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    senderUserUuid: profile.ownerUserUuid,
    receiverUserUuid: params.receiverUserUuid,
    receiverAgreementPublicKeyBase64Url: params.receiverAgreementPublicKeyBase64Url,
    ...(params.messageBody !== undefined ? { messageBody: params.messageBody } : {}),
    ...(params.messagePayload !== undefined ? { messagePayload: params.messagePayload } : {}),
    messageUuid: params.messageUuid,
    messageKeyId: params.messageKeyId,
    createdAt: params.createdAt,
  });
}

/** Parameters of {@link buildGroupWire}. */
export type FacadeBuildGroupWireParams = Readonly<{
  /** Authenticated sender and owner of the facade profile. */
  ownerUserUuid: string;
  /** Server-issued group conversation id (never derived from a user pair). */
  conversationUuid: string;
  /** Other active members; the facade always adds the sender self-copy row. */
  recipients: readonly FscpGroupRecipientRef[];
  /** One text block; exactly one of `messageBody` and `messagePayload` must be set. */
  messageBody?: string;
  /** Raw plaintext object (blocks, reply, media); exactly one of `messageBody` and `messagePayload`. */
  messagePayload?: FscpMessagePayload;
  messageUuid: string;
  messageKeyId: string;
  /** RFC3339 UTC timestamp; the facade reads no ambient clock. */
  createdAt: string;
}>;

/** Build one signed `fscpg1:` group wire from the stored facade profile. */
export async function buildGroupWire(params: FacadeBuildGroupWireParams): Promise<string> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.buildGroupWire({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    conversationUuid: params.conversationUuid,
    senderUserUuid: profile.ownerUserUuid,
    recipients: params.recipients,
    ...(params.messageBody !== undefined ? { messageBody: params.messageBody } : {}),
    ...(params.messagePayload !== undefined ? { messagePayload: params.messagePayload } : {}),
    messageUuid: params.messageUuid,
    messageKeyId: params.messageKeyId,
    createdAt: params.createdAt,
  });
}

/** Whether `wire` is an FCS-2 (`fscp2:`) wire the durable v2 store opens. */
function isFscpV2Wire(wire: string): boolean {
  return wire.startsWith(FSCP_WIRE_PREFIX_V2);
}

/** Non-empty string guard for the preview sender pair coming in through an optional context. */
function isNonEmptyWireId(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** A stored display string, or the wire default when the field is absent. */
function keptString(keepDisplayFields: boolean, value: unknown, fallback: string): string {
  return keepDisplayFields && typeof value === "string" && value.length > 0 ? value : fallback;
}

/** A stored display number, or the wire default when the field is absent. */
function keptNumber(keepDisplayFields: boolean, value: unknown, fallback: number): number {
  return keepDisplayFields && typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

/** A stored waveform, or the empty one the wire path renders. */
function keptWaveform(keepDisplayFields: boolean, value: unknown): number[] {
  if (!keepDisplayFields || !Array.isArray(value)) return [];
  return value.filter(
    (sample): sample is number => typeof sample === "number" && Number.isFinite(sample),
  );
}

/**
 * Normalize one v2 plaintext onto the local chat model.
 *
 * `keepDisplayFields` is `false` for the wire path: §6.2 strips the media display fields, so a
 * block gets the reader defaults (an image is FRI by construction, voice and video get neutral
 * values). The stored own-plaintext path passes `true` and keeps the fields the sender rendered
 * with, falling back to the same defaults only for a field that is absent.
 */
function normalizePlaintext(raw: unknown, keepDisplayFields: boolean): FscpMessagePlaintext {
  if (typeof raw !== "object" || raw === null) {
    throw new Error("FSCP v2 plaintext is malformed");
  }
  const object = raw as Record<string, unknown>;
  if (object.type !== "blocks" || !Array.isArray(object.blocks)) {
    throw new Error("FSCP v2 plaintext is malformed");
  }
  const blocks: FscpMessageBlock[] = [];
  for (const block of object.blocks) {
    if (typeof block !== "object" || block === null) continue;
    const record = block as Record<string, unknown>;
    if (record.kind === "text" && typeof record.body === "string") {
      blocks.push({ kind: "text", body: record.body });
      continue;
    }
    if (
      typeof record.assetUuid !== "string" ||
      typeof record.encryption !== "object" ||
      record.encryption === null
    ) {
      continue;
    }
    const encryption = record.encryption as FscpMediaEncryption;
    if (record.kind === "image") {
      blocks.push({
        kind: "image",
        assetUuid: record.assetUuid,
        // v2 images are FRI-encoded before sealing; the reader refuses a non-FRI image.
        contentType: keptString(keepDisplayFields, record.contentType, "image/x-flora-frc-i"),
        encryption,
      });
    } else if (record.kind === "voice") {
      blocks.push({
        kind: "voice",
        assetUuid: record.assetUuid,
        contentType: keptString(keepDisplayFields, record.contentType, "application/octet-stream"),
        durationMs: keptNumber(keepDisplayFields, record.durationMs, 0),
        waveform: keptWaveform(keepDisplayFields, record.waveform),
        encryption,
      });
    } else if (record.kind === "video") {
      blocks.push({
        kind: "video",
        assetUuid: record.assetUuid,
        contentType: keptString(keepDisplayFields, record.contentType, "application/octet-stream"),
        durationMs: keptNumber(keepDisplayFields, record.durationMs, 0),
        width: keptNumber(keepDisplayFields, record.width, 0),
        height: keptNumber(keepDisplayFields, record.height, 0),
        encryption,
      });
    } else {
      blocks.push({ kind: "unknown", originalKind: String(record.kind ?? "") });
    }
  }
  const replyTo = normalizeV2ReplyRef(object.replyTo);
  return {
    type: "blocks",
    // The local chat model is version-neutral; the wire version stays in the wire.
    version: 1,
    blocks,
    clientCreatedAt:
      typeof object.clientCreatedAt === "string"
        ? object.clientCreatedAt
        : new Date().toISOString(),
    ...(replyTo === undefined ? {} : { replyTo }),
  };
}

function normalizeV2ReplyRef(raw: unknown): FscpMessageReplyRef | undefined {
  if (typeof raw !== "object" || raw === null) return undefined;
  const record = raw as Record<string, unknown>;
  if (
    typeof record.messageUuid !== "string" ||
    typeof record.authorDisplayName !== "string" ||
    typeof record.preview !== "string"
  ) {
    return undefined;
  }
  return {
    messageUuid: record.messageUuid,
    authorDisplayName: record.authorDisplayName,
    preview: record.preview,
  };
}

/** Local-copy lookup the caller passes for an own `fscp2:` row. */
type OwnV2PlaintextLookup = Readonly<{ messageUuid?: string; wire?: string }>;

/**
 * Read the plaintext the store persisted when this device sent one of its own v2 messages.
 *
 * The id is tried before the wire: a thread row carries the server-persisted `messageUuid`, which
 * v2 mints independently of the `messageUuid` inside the wire, so only the wire is a reliable key
 * there. `null` means "the store has nothing to offer" and the caller falls back to its receive
 * entry: the checked receive for a rendered thread, the read-only preview decrypt for a preview. An
 * absent record, an unusable lookup and any store failure land there. A record the store does
 * return is authoritative, so a malformed one fails as `malformedPlaintext` rather than being
 * re-read from the wire, which cannot open an own send (`fscp_v2.md` §6.3).
 */
async function readOwnV2Plaintext(
  ownerUserUuid: string,
  lookup: OwnV2PlaintextLookup,
): Promise<FscpMessagePlaintext | null> {
  const { messageUuid, wire } = lookup;
  if (messageUuid === undefined && wire === undefined) return null;
  let record: FscpV2OwnPlaintext | null = null;
  try {
    const facade = await getV2Facade(ownerUserUuid);
    if (messageUuid !== undefined) {
      record = await facade.ownPlaintext(messageUuid);
    }
    if (record === null && wire !== undefined) {
      record = await facade.ownPlaintextForWire(wire);
    }
  } catch {
    // A store that cannot answer is not a read failure: receive still has its say below.
    return null;
  }
  if (record === null) return null;
  try {
    return normalizePlaintext(record.plaintext, true);
  } catch {
    throw new FscpFacadeError(
      "FSCP v2 plaintext is malformed",
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
  }
}

/**
 * Open one `fscp2:` wire through the durable v2 store and normalize its plaintext.
 *
 * `mode` picks the receive entry. `"thread"` is the rendered read: the checked receive persists
 * replay/session and records the TOFU identity anchor, the single durable accept. `"preview"` is
 * the chat-list and media read: the preview decrypt writes nothing, so a preview never binds the
 * sender anchor or consumes the replay before the thread read.
 *
 * The sender pins are enforced twice: here against the wire's top-level sender facts (a
 * mismatching pair fails with `senderMismatch` before any local-copy, store or history lookup) and
 * inside the v2 kernel against the verified envelope sender. A dropped wire or an empty plaintext
 * is a decrypt failure, and a plaintext that is not JSON of the frozen block shape is
 * `malformedPlaintext`.
 *
 * An own send is read from the local copy first in both modes (`fscp_v2.md` §6.3: this device is
 * not a recipient of its own message, so `receive` cannot open it after a reload); a miss falls
 * back to the receive entry of `mode`.
 *
 * A `senderIdentityRebind` failure (D54) is a decrypt failure in both modes: it maps onto
 * `bodyDecryptFailed` so the UI shows the canonical text, while any warning stays in the v2 module
 * queue. A kernel `senderMismatch` maps onto the v1 `senderMismatch` error. Every other
 * `FscpV2FacadeError` crosses as-is and the UI maps it by code.
 */
async function openV2Envelope(
  ownerUserUuid: string,
  wire: string,
  senderUserUuid: string,
  senderDeviceUuid: string,
  context: OpenThreadEnvelopeV2Context | undefined,
  mode: "thread" | "preview",
  own?: OwnV2PlaintextLookup,
): Promise<FscpMessagePlaintext> {
  const normalizedSenderUserUuid = senderUserUuid.trim().toLowerCase();
  const normalizedSenderDeviceUuid = senderDeviceUuid.trim().toLowerCase();
  const facts = readV2WireSenderFacts(wire);
  if (
    facts !== null &&
    (facts.senderUserUuid.trim().toLowerCase() !== normalizedSenderUserUuid ||
      facts.senderDeviceUuid.trim().toLowerCase() !== normalizedSenderDeviceUuid)
  ) {
    throw new FscpFacadeError(
      "FSCP sender does not match the pinned sender",
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );
  }
  const remember = (plain: FscpMessagePlaintext): FscpMessagePlaintext => {
    captureV2HistoryBackupPlaintext(ownerUserUuid, wire, plain);
    return plain;
  };
  const fallbackFromHistory = async (): Promise<FscpMessagePlaintext | null> => {
    const preserved = await lookupV2HistoryBackupPlaintext(ownerUserUuid, wire);
    if (preserved === null) return null;
    try {
      return normalizePlaintext(preserved, true);
    } catch {
      return null;
    }
  };
  if (normalizedSenderUserUuid === ownerUserUuid.trim().toLowerCase()) {
    const stored = await readOwnV2Plaintext(ownerUserUuid, own ?? {});
    if (stored !== null) return remember(stored);
  }
  const senderFacts: V2SenderFacts =
    context?.senderDeviceStatus !== undefined && context?.senderEpochCurrent !== undefined
      ? {
          senderDeviceStatus: context.senderDeviceStatus,
          senderEpochCurrent: context.senderEpochCurrent,
        }
      : await resolveV2SenderFacts(
          ownerUserUuid,
          normalizedSenderUserUuid,
          normalizedSenderDeviceUuid,
        );
  const request: FscpV2ReceiveRequest = {
    wire,
    senderUserUuid: normalizedSenderUserUuid,
    senderDeviceUuid: normalizedSenderDeviceUuid,
    senderDeviceStatus: context?.senderDeviceStatus ?? senderFacts.senderDeviceStatus,
    senderEpochCurrent: context?.senderEpochCurrent ?? senderFacts.senderEpochCurrent,
    // A wire the server accepted for this viewer is inside the retained window by definition;
    // the server is the only party that can see the eviction, and a stored exact replay passes
    // the gate before this flag is read. A caller that knows the revision is evicted passes false.
    senderBundleRevisionRetained: context?.senderBundleRevisionRetained ?? true,
    receivedAtUnixSeconds: context?.receivedAtUnixSeconds ?? Math.floor(Date.now() / 1000),
  };
  let outcome: FscpV2ReceiveOutcome;
  try {
    outcome =
      mode === "preview"
        ? await receiveV2Preview(ownerUserUuid, request)
        : await receiveV2(ownerUserUuid, request);
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.senderMismatch
    ) {
      throw new FscpFacadeError(
        "FSCP sender does not match the pinned sender",
        FSCP_FACADE_ERROR_CODES.senderMismatch,
      );
    }
    const preserved = await fallbackFromHistory();
    if (preserved !== null) return preserved;
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind
    ) {
      throw new FscpFacadeError(
        "FSCP v2 sender identity changed",
        FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
      );
    }
    throw error;
  }
  if (outcome.outcome === "dropped" || outcome.plaintextJson === null) {
    const preserved = await fallbackFromHistory();
    if (preserved !== null) return preserved;
    throw new FscpFacadeError(
      "FSCP v2 wire was already consumed",
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
  }
  try {
    return remember(normalizePlaintext(JSON.parse(outcome.plaintextJson), false));
  } catch {
    const preserved = await fallbackFromHistory();
    if (preserved !== null) return preserved;
    throw new FscpFacadeError(
      "FSCP v2 plaintext is malformed",
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
  }
}

/**
 * Open one rendered thread message with the pinned entry.
 *
 * A sender or device other than the pinned pair fails with `senderMismatch`: this is the read path
 * that decides what the thread shows. When the sealed store already holds the profile (a wasm
 * restore or any entry after the migration session), the facade exports no record back, so the
 * read goes through the store-backed unpinned entry and checks the authenticated envelope sender
 * against the pins before returning any plaintext.
 *
 * An `fscp2:` wire is dispatched to the durable v2 store before any v1 profile work, so a device
 * without v1 material still opens a v2 wire.
 */
export async function openThreadEnvelope(
  params: OpenThreadEnvelopeParams,
): Promise<FscpMessagePlaintext> {
  if (isFscpV2Wire(params.wire)) {
    return openV2Envelope(
      params.ownerUserUuid,
      params.wire,
      params.expectedSenderUserUuid,
      params.expectedSenderDeviceUuid,
      params.v2,
      "thread",
      // The wire is the reliable key: a v2 thread row carries a server-minted id, not the one
      // inside the wire the store recorded.
      { messageUuid: params.messageUuid, wire: params.wire },
    );
  }
  // A legacy `fscp1:` row only opens on a device that still holds v1 material. Publishing the
  // opened plaintext into the account's encrypted v2 history is what lets a v2-only device (a
  // fresh install, which never receives v1 keys after the cutover) render the same history.
  const rememberLegacy = (plain: FscpMessagePlaintext): FscpMessagePlaintext => {
    captureV2HistoryBackupPlaintext(params.ownerUserUuid, params.wire, plain);
    return plain;
  };
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  if (profile.recordJson === null) {
    const opened = await facade.openDmEnvelopeUnpinned({
      ownerUserUuid: profile.ownerUserUuid,
      profileId: FSCP_PROFILE_ID,
      wire: params.wire,
      viewerUserUuid: profile.ownerUserUuid,
      ...(params.allowUnsignedLegacy !== undefined
        ? { allowUnsignedLegacy: params.allowUnsignedLegacy }
        : {}),
    });
    const senderUserUuid = opened.envelope.senderUserUuid.trim().toLowerCase();
    const senderDeviceUuid = opened.envelope.senderDeviceUuid.trim().toLowerCase();
    if (
      senderUserUuid !== params.expectedSenderUserUuid.trim().toLowerCase() ||
      senderDeviceUuid !== params.expectedSenderDeviceUuid.trim().toLowerCase()
    ) {
      // The envelope fields are authenticated by the wire; the check happens before the plaintext
      // crosses back to the caller, so a mismatching sender never surfaces any content.
      throw new FscpFacadeError(
        "FSCP sender does not match the pinned sender",
        FSCP_FACADE_ERROR_CODES.senderMismatch,
      );
    }
    return rememberLegacy(toMessagePlaintext(opened.plaintext));
  }
  const state = getSessionState(profile, profile.recordJson, facade);
  const opened = facade.openDmEnvelope({
    state,
    wire: params.wire,
    viewerUserUuid: profile.ownerUserUuid,
    expectedSenderUserUuid: params.expectedSenderUserUuid,
    expectedSenderDeviceUuid: params.expectedSenderDeviceUuid,
    ...(params.allowUnsignedLegacy !== undefined
      ? { allowUnsignedLegacy: params.allowUnsignedLegacy }
      : {}),
  });
  return rememberLegacy(toMessagePlaintext(opened));
}

/** Parameters of {@link openPreviewEnvelope}. */
/** Parameters of {@link openGroupWire}. */
export type FacadeOpenGroupWireParams = Readonly<{
  /** Authenticated viewer and owner of the facade profile. */
  ownerUserUuid: string;
  /** `fscpg1:` wire of one rendered group message. */
  wire: string;
  /** Account whose RKE row opens this wire. */
  viewerUserUuid: string;
}>;

/**
 * Open one `fscpg1:` group wire for a rendered row.
 *
 * The v1 group read authenticates the sender key embedded in the wire, not the account binding; the
 * roster is validated on the send path, and this entry returns the plaintext only.
 */
export async function openGroupWire(params: FacadeOpenGroupWireParams): Promise<FscpMessagePlaintext> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  const opened = await facade.openGroupWire({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    wire: params.wire,
    viewerUserUuid: params.viewerUserUuid,
  });
  return toMessagePlaintext(opened.plaintext);
}

/** Parameters of {@link openPreviewEnvelope}. */
export type OpenPreviewEnvelopeParams = Readonly<{
  /** Authenticated viewer and owner of the facade profile. */
  ownerUserUuid: string;
  /** `fscp1:` or `fscp2:` wire of a chat-list preview or a media preload. */
  wire: string;
  /** Read pre-signing archives; defaults to `false`. */
  allowUnsignedLegacy?: boolean;
  /** Sender context of an `fscp2:` wire; the sender pair is required there (a row names its sender). */
  v2?: OpenPreviewEnvelopeV2Context;
}>;

/**
 * Open one wire without a sender pin.
 *
 * Preview-only: the chat list and the media preload never render a message, so they cannot use the
 * pinned entry. An `fscp2:` preview still needs a sender pair for the store gate, which the chat
 * list derives from the direction of the row's last message. Rendered threads must call
 * {@link openThreadEnvelope} instead.
 *
 * An `fscp2:` wire decrypts through the read-only preview entry with the sender pair the caller
 * names in {@link OpenPreviewEnvelopeParams.v2}: nothing is persisted, so a preview never binds a
 * sender anchor or consumes the replay the thread read needs. The pair must name the wire's actual
 * sender (a mismatch fails with `senderMismatch`), and a missing pair fails as a decrypt failure
 * rather than opening a wire with an empty sender context.
 */
export async function openPreviewEnvelope(
  params: OpenPreviewEnvelopeParams,
): Promise<FscpMessagePlaintext> {
  if (isFscpV2Wire(params.wire)) {
    const context = params.v2;
    if (
      !context ||
      !isNonEmptyWireId(context.senderUserUuid) ||
      !isNonEmptyWireId(context.senderDeviceUuid)
    ) {
      throw new FscpFacadeError(
        "FSCP v2 preview has no sender context",
        FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
      );
    }
    return openV2Envelope(
      params.ownerUserUuid,
      params.wire,
      context.senderUserUuid,
      context.senderDeviceUuid,
      context,
      "preview",
      { wire: params.wire },
    );
  }
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  const opened = await facade.openDmEnvelopeUnpinned({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    wire: params.wire,
    viewerUserUuid: profile.ownerUserUuid,
    ...(params.allowUnsignedLegacy !== undefined
      ? { allowUnsignedLegacy: params.allowUnsignedLegacy }
      : {}),
  });
  return toMessagePlaintext(opened.plaintext);
}

/** Parameters of {@link buildOrganizerWire}. */
export type FacadeBuildOrganizerWireParams = Readonly<{
  /** Authenticated owner of the facade profile. */
  ownerUserUuid: string;
  /** Caller-assigned revision, normally `current + 1`; at least 1. */
  revision: number;
  /** Raw organizer state; the kernel normalises it before sealing. */
  state: FscpOrganizerState;
  /** `updatedAt` bound by the body AAD and the signature; the facade reads no ambient clock. */
  updatedAt: string;
  /** Instant in milliseconds for the normalisation fallback. */
  nowMs: number;
}>;

/** Build one signed `fscporg1:` organizer wire from the stored facade profile. */
export async function buildOrganizerWire(
  params: FacadeBuildOrganizerWireParams,
): Promise<string> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.buildOrganizerWire({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    revision: params.revision,
    state: params.state,
    updatedAt: params.updatedAt,
    nowMs: params.nowMs,
  });
}

/** Parameters of {@link openOrganizerWire}. */
export type FacadeOpenOrganizerWireParams = Readonly<{
  /** Authenticated owner of the facade profile. */
  ownerUserUuid: string;
  /** `fscporg1:` organizer wire. */
  wire: string;
  /** `createdAtMs` default for a state that omits it. */
  createdAtMs: number;
  /** `clientUpdatedAt` default for a state that omits it. */
  clientUpdatedAt: string;
}>;

/** Open one `fscporg1:` organizer wire owned by the account. */
export async function openOrganizerWire(
  params: FacadeOpenOrganizerWireParams,
): Promise<FscpOrganizerOpenedState> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.openOrganizerWire({
    ownerUserUuid: profile.ownerUserUuid,
    profileId: FSCP_PROFILE_ID,
    wire: params.wire,
    createdAtMs: params.createdAtMs,
    clientUpdatedAt: params.clientUpdatedAt,
  });
}

/** Preview text of one opened plaintext (`plaintextToPreview` in Rust). */
export async function plaintextPreview(plaintext: FscpMessagePlaintext): Promise<string> {
  const facade = await getFscpFacade();
  return facade.plaintextPreview(plaintext);
}

/** Parameters of {@link safetyNumber}. */
export type FacadeSafetyNumberParams = Readonly<{
  /** Authenticated viewer and owner of the facade profile. */
  ownerUserUuid: string;
  /** Conversation of the 1:1 session. */
  conversationUuid: string;
  /** Peer identity Ed25519 public key from the last opened inbound wire (TOFU). */
  peerIdentityPublicKeyBase64Url: string;
}>;

/**
 * Safety number v1 over both epoch identities.
 *
 * The viewer's signing public key comes from the facade profile summary; the peer key is the TOFU
 * value the thread already holds. Argument order does not affect the number.
 */
export async function safetyNumber(params: FacadeSafetyNumberParams): Promise<string> {
  const profile = await ensureFacadeProfile(params.ownerUserUuid);
  const facade = await getFscpFacade();
  return facade.safetyNumber({
    keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
    conversationUuid: params.conversationUuid,
    identityPublicKeyA: profile.summary.signingPublicKeyBase64Url,
    identityPublicKeyB: params.peerIdentityPublicKeyBase64Url,
  });
}

/**
 * Safety number v2 (`fscp_v2.md` §9): 128 lowercase hex characters.
 *
 * Both identity pairs travel in `params`, so the call is stateless: no profile is loaded and the
 * lazy wasm facade is the only dependency. The argument order does not affect the number.
 */
export async function safetyNumberV2(params: SafetyNumberV2Params): Promise<string> {
  const facade = await getFscpFacade();
  return facade.safetyNumberV2(params);
}

/** Narrow the facade plaintext root onto the frozen v1 block model the UI renders. */
function toMessagePlaintext(opened: FscpOpenedPlaintext): FscpMessagePlaintext {
  return normalizeFscpMessagePlaintext(opened);
}

