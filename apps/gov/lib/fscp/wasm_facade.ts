/**
 * Civic facade over the ABI-6 wasm FSCP surface (`apps/gov`).
 *
 * Gov keeps no FSCP private key in JavaScript: the sealed profile lives in the wasm store keyed by
 * `(ownerUserUuid, profileId)`, the host transport performs the HTTP, and every entry here returns
 * only a public projection. The legacy TS vault record is copied into the sealed store once and
 * wiped from the TS vault, so the private keys never come back to JS.
 */

import {
  apiGetFrankingDisclosure,
  apiGetFrankingServerKey,
  type FrankingReviewerResult,
} from "@flora/client-core/api";
import type { FscpKeyStorageAdapter } from "@flora/client-core/fscp";
import {
  FscpFacadeError,
  initFscpFacade,
  type FscpBootstrapProjection,
  type FscpBootstrapStatusName,
  type FscpFacade,
  type FscpPendingOperationName,
  type FscpSyncOnLoginResult,
  type FscpTransportFailureClassName,
} from "@flora/client-core/fscp/wasm";
import { initGovApiClient } from "../gov_api_client";
import { govFscpKeyStorage } from "./storage";
import { createGovFscpTransport } from "./transport";

/** Origin namespace of the civic sealed store; never shared with `messaging.*` of Social. */
export const GOV_FSCP_PROFILE_ID = "messaging.gov.flora-s.net.v1";

/** Explicit facade failure; callers surface the code instead of falling back to TS crypto. */
export class GovFscpFacadeError extends Error {
  readonly code: "invalid-owner" | "facade";
  /** Numeric facade code (`FSCP_FACADE_ERROR_CODES`), when the wasm side reported one. */
  readonly facadeCode: number | null;

  constructor(code: GovFscpFacadeError["code"], message: string, facadeCode: number | null = null) {
    super(message);
    this.name = "GovFscpFacadeError";
    this.code = code;
    this.facadeCode = facadeCode;
  }
}

/** Public projection of one resolve: ids and status only, no key material or record JSON. */
export type GovFscpBootstrap = Readonly<{
  status: FscpBootstrapStatusName;
  deviceKeyId: string | null;
  hasLocalMaterial: boolean;
  failureClass?: FscpTransportFailureClassName;
  reason?: FscpPendingOperationName;
}>;

/** Options of {@link govFscpResolve}. */
export type GovFscpResolveOptions = Readonly<{
  /** Account password, when the caller holds one; absent means "cannot restore yet". */
  accountPassword?: string;
  /** Restore from the password backup on this call, ignoring the stored profile. */
  forceRestoreFromBackupOnLogin?: boolean;
}>;

/** Options of {@link govFscpSyncOnLogin}. */
export type GovFscpSyncOnLoginOptions = Readonly<{
  /** `true` only where the password was just proven current (login / registration). */
  authoritativeOverwrite?: boolean;
}>;

/** Input of {@link govReviewFrankingDisclosure}; ids only, never key bytes. */
export type GovReviewFrankingDisclosureInput = Readonly<{
  reportUuid: string;
  persistedMessageUuid: string;
  viewerUserUuid: string;
}>;

let facadePromise: Promise<FscpFacade> | null = null;

/** Install or remove the test facade and drop the singleton. Production never calls this. */
export function setGovFscpFacadeForTests(facade: FscpFacade | null): void {
  facadePromise = facade === null ? null : Promise.resolve(facade);
}

let keyStorageForTests: FscpKeyStorageAdapter | null = null;

/** Install or remove the key storage seam; production never calls this. */
export function setGovFscpKeyStorageForTests(storage: FscpKeyStorageAdapter | null): void {
  keyStorageForTests = storage;
}

function keyStorage(): FscpKeyStorageAdapter {
  return keyStorageForTests ?? govFscpKeyStorage;
}

type GovFscpFrankingApi = Readonly<{
  disclosure: typeof apiGetFrankingDisclosure;
  serverKey: typeof apiGetFrankingServerKey;
}>;

let frankingApiForTests: GovFscpFrankingApi | null = null;

/** Install or remove the franking API seam; production never calls this. */
export function setGovFscpFrankingApiForTests(api: GovFscpFrankingApi | null): void {
  frankingApiForTests = api;
}

/** The one facade of this page, with the Gov host transport installed exactly once. */
export async function initGovFscpFacade(): Promise<FscpFacade> {
  if (facadePromise === null) {
    const created = (async () => {
      const facade = await initFscpFacade();
      facade.setTransport(createGovFscpTransport());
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
 * Resolve what this device should do about the account's E2E keys inside Rust.
 *
 * A legacy vault record is migrated once, only while the sealed store is empty; after that the
 * sealed profile is the only source of truth. Gov is restore-only for identity: the local
 * profile never wins over the account backup (`govSyncFscpOnLogin` semantics).
 */
export async function govFscpResolve(
  ownerUserUuid: string,
  options: GovFscpResolveOptions = {},
): Promise<GovFscpBootstrap> {
  const owner = requireOwner(ownerUserUuid);
  try {
    const facade = await initGovFscpFacade();
    await migrateLegacyProfile(facade, owner);
    const projection = await facade.resolveMaterial({
      ownerUserUuid: owner,
      profileId: GOV_FSCP_PROFILE_ID,
      ...(options.accountPassword !== undefined
        ? { accountPassword: options.accountPassword }
        : {}),
      preferBackupOverLocal: false,
      ...(options.forceRestoreFromBackupOnLogin !== undefined
        ? { forceRestoreFromBackupOnLogin: options.forceRestoreFromBackupOnLogin }
        : {}),
    });
    return projectBootstrap(projection);
  } catch (error: unknown) {
    throw toGovFacadeError(error);
  }
}

/**
 * Resolve the device material, then heal or create the server password backup inside Rust.
 *
 * The flags mirror `govSyncFscpOnLogin`: the civic origin never publishes a stale local vault over
 * the account keys and restores from the password backup on login.
 */
export async function govFscpSyncOnLogin(
  ownerUserUuid: string,
  accountPassword: string,
  options: GovFscpSyncOnLoginOptions = {},
): Promise<FscpSyncOnLoginResult> {
  const owner = requireOwner(ownerUserUuid);
  try {
    const facade = await initGovFscpFacade();
    await migrateLegacyProfile(facade, owner);
    return await facade.syncOnLogin({
      ownerUserUuid: owner,
      profileId: GOV_FSCP_PROFILE_ID,
      accountPassword,
      preferBackupOverLocal: false,
      forceRestoreFromBackupOnLogin: true,
      autoPublishOnMismatch: false,
      authoritativeOverwrite: options.authoritativeOverwrite ?? false,
    });
  } catch (error: unknown) {
    throw toGovFacadeError(error);
  }
}

/**
 * Review one franking disclosure for this profile's own device.
 *
 * Fetches the frozen disclosure and server-key DTOs, then hands the ciphertext, the wraps, the
 * `ownItems` roster and the report scope to Rust. The agreement private key never leaves wasm, and
 * the result carries only message blocks and the verdict.
 */
export async function govReviewFrankingDisclosure(
  input: GovReviewFrankingDisclosureInput,
): Promise<FrankingReviewerResult> {
  // The getters use the configured client-core session, exactly like the rest of Gov.
  initGovApiClient();
  const disclosureApi = frankingApiForTests?.disclosure ?? apiGetFrankingDisclosure;
  const serverKeyApi = frankingApiForTests?.serverKey ?? apiGetFrankingServerKey;
  const [disclosure, serverKey] = await Promise.all([
    disclosureApi(input.reportUuid),
    serverKeyApi(),
  ]);

  const facade = await initGovFscpFacade();
  // The wrap AAD is bound to the exact report scope the server sealed; the TS reviewer trimmed
  // both ids before unwrapping, so keep that parity here.
  const viewerUserUuid = input.viewerUserUuid.trim();
  const persistedMessageUuid = input.persistedMessageUuid.trim();
  try {
    return await facade.reviewFrankingDisclosure({
      ownerUserUuid: viewerUserUuid,
      profileId: GOV_FSCP_PROFILE_ID,
      persistedMessageUuid,
      viewerUserUuid,
      disclosureCiphertext: disclosure.disclosureCiphertext,
      wraps: disclosure.wraps.map(({ deviceUuid, wrappedKey }) => ({ deviceUuid, wrappedKey })),
      ownItems: serverKey.wrapTargets.ownItems.map(
        ({ deviceUuid, agreementPublicKeyBase64Url }) => ({ deviceUuid, agreementPublicKeyBase64Url }),
      ),
      // An absent server key is forwarded as empty; the facade fails with its own input code.
      serverFrankingPublicKeyBase64Url: serverKey.publicKeyBase64Url ?? "",
    });
  } catch (error: unknown) {
    throw toGovFacadeError(error);
  }
}

/**
 * Drop the sealed profile and the legacy vault record so the migration source cannot resurrect.
 *
 * Sign-out calls this with the session owner; both wipes are best-effort, so a locked vault or
 * an unreadable sealed store never blocks leaving the civic session.
 */
export async function govClearFscpProfile(ownerUserUuid: string): Promise<void> {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  try {
    const facade = await initGovFscpFacade();
    await facade.profileClear({ ownerUserUuid: owner, profileId: GOV_FSCP_PROFILE_ID });
  } catch {
    // The sealed store may be unavailable; the legacy wipe below still prevents resurrection.
  }
  try {
    await keyStorage().clearProfile(owner);
  } catch {
    // The vault may be unavailable; the sealed store was already asked to drop its copy.
  }
}

/**
 * Drop every sealed profile of the Gov origin and every legacy vault record.
 *
 * Sign-out uses this only when the owner cannot be read from the session; both wipes are
 * best-effort, so an unreadable sealed store or vault never blocks leaving the civic session.
 */
export async function govClearAllFscpProfiles(): Promise<void> {
  try {
    const facade = await initGovFscpFacade();
    await facade.profileClearAll({ profileId: GOV_FSCP_PROFILE_ID });
  } catch {
    // The sealed store may be unavailable; the legacy wipe below still runs.
  }
  try {
    await keyStorage().clearAllProfiles();
  } catch {
    // The vault may be unavailable; the sealed store was already asked to drop its copies.
  }
}

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

function requireOwner(ownerUserUuid: string): string {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) {
    throw new GovFscpFacadeError("invalid-owner", "Не удалось определить аккаунт FSCP.");
  }
  return owner;
}

/**
 * Copy the legacy vault record into the sealed store exactly once, then wipe the TS copy.
 *
 * The sealed store wins as soon as it holds a profile: a wasm restore writes the restored record
 * there, while the legacy record may be stale or already absent. Dropping the legacy record right
 * after the persist keeps the private keys out of JS on every later resolve.
 */
async function migrateLegacyProfile(facade: FscpFacade, ownerUserUuid: string): Promise<void> {
  const stored = await facade.profileLoad({
    ownerUserUuid,
    profileId: GOV_FSCP_PROFILE_ID,
  });
  if (stored !== null) return;
  const legacyRecord = await keyStorage().getProfile(ownerUserUuid);
  if (!legacyRecord) return;
  await facade.profilePersist({
    ownerUserUuid,
    profileId: GOV_FSCP_PROFILE_ID,
    recordJson: JSON.stringify(legacyRecord),
  });
  await keyStorage().clearProfile(ownerUserUuid);
}

function projectBootstrap(projection: FscpBootstrapProjection): GovFscpBootstrap {
  return {
    status: projection.status,
    deviceKeyId: projection.deviceKeyId ?? null,
    hasLocalMaterial: projection.hasLocalMaterial,
    ...(projection.failureClass !== undefined ? { failureClass: projection.failureClass } : {}),
    ...(projection.reason !== undefined ? { reason: projection.reason } : {}),
  };
}

/** Preserve the facade code; never fall back to TS crypto. */
function toGovFacadeError(error: unknown): Error {
  if (error instanceof FscpFacadeError) {
    return new GovFscpFacadeError("facade", error.message, error.code);
  }
  return error instanceof Error
    ? error
    : new GovFscpFacadeError("facade", "FSCP facade call failed.");
}
