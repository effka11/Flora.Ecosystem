/**
 * FSCP shadow-import driver (`W2c1a`; `legacy_state_migration.md` §2, `client_state_envelope.md`
 * §6, plan [`p3_3c5_idb_state.md`](../../../documents/plan/p3_3c5_idb_state.md) §4).
 *
 * The driver is the only place that reads the legacy TS sources and the only place that talks to
 * the wasm writer (`flora-client-web`, `fscp` profile). The split is deliberate:
 *
 * - the browser reads the sealed vault, `localStorage` and the flat keys — Rust cannot;
 * - the decrypted server key backup comes from the existing unlock path
 *   (`GET /api/messaging/e2e/key-backup` + `decryptKeyBackup`);
 * - the *decision* of what to write stays in the Rust planner behind
 *   `planShadowImport`/`applyShadowImport`, so the envelope format and `migration_id` are never
 *   re-implemented in TypeScript.
 *
 * Guarantees of this slice (`W2c1a` shadow import, production write stays off):
 *
 * - the flag `NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT` is off by default; without it the TS state
 *   stays the source of truth and this module does nothing;
 * - every run holds the `flora-fscp-import` Web Lock, never `flora-auth-refresh`;
 * - the namespace is `social.web.shadow.v1`; production `kind`/`revision` are never touched;
 * - legacy sources are never wiped — cleanup belongs to the production readback (`W2c2`);
 * - a KDF/AEAD failure while opening the key backup skips `fscp.keyBackup` (and the session that
 *   derives from it) instead of writing a partial backup;
 * - the non-secret marker `flora.fscp.legacyImport.v1.<account_id>` records status only; import
 *   idempotency itself rests on the envelope `revision`/`migration_id`.
 */

import type { KeyBackupPayloadOut, KeyBackupPlaintext } from "@flora/client-core/fscp";
import type { FscpProfileRecord } from "@flora/client-core/fscp";
import {
  FSCP_LS_OWNER,
  fscpLsProfileKey,
  normalizeOwnerNorm,
  parseLegacyProfileJson,
  readLegacyFlatMaterial,
  type FscpLegacyStorage,
} from "./legacy_sources";
import {
  getDefaultFscpSealedVault,
  unsealProfileRecord,
  type FscpSealedVault,
} from "./sealed_vault";

/** Build flag; anything but `"1"` keeps the TS state authoritative. */
export const FSCP_SHADOW_IMPORT_FLAG_ENV = "NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT";
/** Storage namespace of the shadow import (`legacy_state_migration.md` §2.1). */
export const FSCP_SHADOW_PROFILE_ID = "social.web.shadow.v1";
/** Dedicated import lock; the auth refresh lock is a different owner and must not be reused. */
export const FSCP_SHADOW_IMPORT_LOCK = "flora-fscp-import";
/** Non-secret import marker prefix (`legacy_state_migration.md` §2.2). */
export const FSCP_SHADOW_MARKER_PREFIX = "flora.fscp.legacyImport.v1.";
/** Static path of the `fscp` wasm artifact (`scripts/build_flora_client_wasm.ts`). */
export const FSCP_SHADOW_WASM_MODULE_PATH = "/flora_client/flora_client_web.js";
/** IndexedDB database of `IdbStateStore` (`flora_client_web/src/web/state_store.rs`). */
const STATE_DB_NAME = "flora-client-state";
/** Schema version of that database: `1` = envelopes + keys, `2` adds `keyMeta` (P3-4b). */
const STATE_DB_VERSION = 2;
/** Object stores of that database: envelopes, non-extractable key handles, keyring records. */
const STATE_DB_STORES = ["envelopes", "keys", "keyMeta"] as const;

/** The wasm exports this driver uses. */
export type FscpShadowWasm = {
  /** Planner output for the driver input: `{ accountId, profileId, steps[] }`. */
  planShadowImport(inputJson: string): string;
  /** Apply the same input; resolves to `{ written, alreadyImported }`. */
  applyShadowImport(inputJson: string): Promise<string>;
  /**
   * Rehearse the production import: `{ accountId, profileId, wouldWrite, alreadyPresent }`.
   *
   * Optional because the artifact is served as a static file: a stale build without the export must
   * be reported, not crash the dry run.
   */
  dryRunProductionImport?(inputJson: string): Promise<string>;
};

/** The decrypted server key backup, straight from the unlock path. */
export type FscpShadowKeyBackupSource = {
  payload: KeyBackupPayloadOut;
  plaintext: KeyBackupPlaintext;
};

/** Where the profile came from; `null` when no source produced one. */
export type FscpShadowProfileSource = "sealed-vault" | "localStorage" | "flat";

/** What the driver managed to read from the legacy sources. */
export type FscpShadowSources = {
  accountId: string;
  legacyOwner: string | null;
  profile: FscpProfileRecord | null;
  profileSource: FscpShadowProfileSource | null;
  keyBackup: FscpShadowKeyBackupSource | null;
  keyBackupSkipped: boolean;
};

/** Exactly the shape `plan_from_json` accepts (`deny_unknown_fields`). */
export type FscpShadowImportInputJson = {
  accountId: string;
  profileId: string;
  legacyOwner: string | null;
  profile: FscpProfileRecord | null;
  keyBackup: FscpShadowKeyBackupSource | null;
};

/** Non-secret status marker written next to the legacy sources. */
export type FscpShadowImportMarker = {
  status: "done" | "partial" | "failed";
  migrationId: string;
  kinds: string[];
  date: string;
};

/** Terminal state of one driver run. */
export type FscpShadowImportStatus =
  | "disabled"
  | "done"
  | "partial"
  | "failed"
  | "skipped"
  | "already-done";

/** Why a run wrote nothing. */
export type FscpShadowSkipReason =
  | "flag-off"
  | "invalid-account"
  | "foreign-owner"
  | "no-sources";

/** Machine-readable failure code; never carries source material. */
export type FscpShadowImportErrorCode =
  | "malformed-profile"
  | "wasm-unavailable"
  | "planner-failed"
  | "apply-failed";

/** Result of one run, safe to surface in UI/telemetry. */
export type FscpShadowImportOutcome = {
  status: FscpShadowImportStatus;
  reason: FscpShadowSkipReason | null;
  written: string[];
  alreadyImported: string[];
  kinds: string[];
  migrationId: string | null;
  keyBackupSkipped: boolean;
  error: FscpShadowImportErrorCode | null;
};

/** Loader of the legacy source list; the default reads the server backup with `password`. */
export type FscpShadowKeyBackupLoader = (password: string) => Promise<FscpShadowKeyBackupSource | null>;

/** Everything a run may vary; every field has a production default. */
export type FscpShadowImportConfig = {
  /** `userUuid` of the server session (never the localStorage owner tag). */
  accountId: string;
  /** Unlock password, when it is still in memory; without it the key backup is skipped. */
  password?: string | null;
  /** Build flag override (tests only). */
  flag?: string | undefined;
  /** `localStorage` override (tests only). */
  storage?: FscpLegacyStorage | null;
  /** Sealed vault override (tests only). */
  vault?: FscpSealedVault | null;
  /** Clock override (marker date). */
  now?: () => Date;
  /** wasm loader override. */
  loadWasm?: () => Promise<FscpShadowWasm | null>;
  /** Key-backup source override; the default performs the real server round-trip. */
  loadKeyBackup?: FscpShadowKeyBackupLoader;
  /** Lock override; the default takes the `flora-fscp-import` Web Lock. */
  withLock?: <T>(run: () => Promise<T>) => Promise<T>;
};

/** `true` only for the exact flag value `"1"`. */
export function isFscpShadowImportEnabled(
  flag: string | undefined = process.env.NEXT_PUBLIC_FLORA_FSCP_SHADOW_IMPORT,
): boolean {
  return flag === "1";
}

/** Account id rule shared with the AAD (`legacy_state_migration.md` §2.1). */
export function normalizeAccountId(raw: string): string {
  return normalizeOwnerNorm(raw);
}

/** Storage key of the non-secret import marker. */
export function fscpShadowMarkerKey(accountId: string): string {
  return `${FSCP_SHADOW_MARKER_PREFIX}${normalizeAccountId(accountId)}`;
}

/** Read the marker; anything other than the exact shape is treated as absent. */
export function readFscpShadowImportMarker(
  storage: FscpLegacyStorage,
  accountId: string,
): FscpShadowImportMarker | null {
  const raw = storage.getItem(fscpShadowMarkerKey(accountId));
  if (raw === null) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
  const marker = parsed as Record<string, unknown>;
  const status = marker.status;
  if (status !== "done" && status !== "partial" && status !== "failed") return null;
  if (typeof marker.migrationId !== "string") return null;
  if (typeof marker.date !== "string" || marker.date.length === 0) return null;
  if (!Array.isArray(marker.kinds)) return null;
  const kinds = marker.kinds.filter((kind): kind is string => typeof kind === "string");
  if (kinds.length !== marker.kinds.length) return null;
  return { status, migrationId: marker.migrationId, kinds, date: marker.date };
}

/** Write the marker; a storage failure must not fail the import (`legacy_state_migration.md` §2.2). */
function writeFscpShadowImportMarker(
  storage: FscpLegacyStorage | null,
  accountId: string,
  marker: FscpShadowImportMarker,
): void {
  if (!storage) return;
  try {
    storage.setItem(fscpShadowMarkerKey(accountId), JSON.stringify(marker));
  } catch {
    // Quota or a blocked store: the marker is advisory, the envelopes are the truth.
  }
}

/** The input JSON of `planShadowImport`/`applyShadowImport`.
 *
 * `profileId` defaults to the shadow namespace; the production dry run passes `social.web.v1` so the
 * same source collection can be rehearsed against the production namespace.
 */
export function buildFscpShadowImportInput(
  sources: FscpShadowSources,
  profileId: string = FSCP_SHADOW_PROFILE_ID,
): FscpShadowImportInputJson {
  return {
    accountId: normalizeAccountId(sources.accountId),
    profileId,
    legacyOwner: sources.legacyOwner,
    profile: sources.profile,
    keyBackup: sources.keyBackup,
  };
}

/**
 * Resolve the legacy profile with the legacy precedence: sealed vault → `localStorage` flat →
 * flat keys. Vault unavailability falls through; a sealed record that exists but does not open
 * fails closed instead of being replaced by a possibly stale plaintext copy
 * (`legacy_state_migration.md` §2, invariant 1).
 */
async function resolveLegacyProfile(
  vault: FscpSealedVault | null,
  storage: FscpLegacyStorage | null,
  ownerNorm: string,
): Promise<
  | { kind: "profile"; record: FscpProfileRecord; source: FscpShadowProfileSource }
  | { kind: "none" }
  | { kind: "malformed" }
> {
  if (vault) {
    try {
      const sealed = await vault.getSealed(ownerNorm);
      if (sealed) {
        const wrapKey = await vault.ensureWrapKey();
        const record = await unsealProfileRecord(wrapKey, ownerNorm, sealed);
        return record
          ? { kind: "profile", record, source: "sealed-vault" }
          : { kind: "malformed" };
      }
    } catch {
      // Vault cannot be read at all (IDB blocked); the plaintext sources stay authoritative.
    }
  }

  if (storage) {
    const raw = storage.getItem(fscpLsProfileKey(ownerNorm));
    if (raw !== null) {
      const record = parseLegacyProfileJson(raw);
      return record ? { kind: "profile", record, source: "localStorage" } : { kind: "malformed" };
    }

    const material = readLegacyFlatMaterial(storage);
    if (material && material.ownerTag === ownerNorm) {
      return {
        kind: "profile",
        source: "flat",
        record: {
          agreementPrivateB64: material.agreementPrivateB64,
          signingPrivateB64: material.signingPrivateB64,
          deviceUuidFromServer: material.deviceUuidFromServer,
        },
      };
    }
  }

  return { kind: "none" };
}

/** Result of reading every legacy source; `foreign-owner` and `malformed` are terminal. */
type CollectResult =
  | { kind: "ok"; sources: FscpShadowSources }
  | { kind: "foreign-owner"; sources: FscpShadowSources }
  | { kind: "malformed"; sources: FscpShadowSources };

/** Read every legacy source exactly once, without mutating any of them. */
export async function collectFscpShadowSources(config: {
  accountId: string;
  storage?: FscpLegacyStorage | null;
  vault?: FscpSealedVault | null;
  password?: string | null;
  loadKeyBackup?: FscpShadowKeyBackupLoader;
}): Promise<CollectResult> {
  const accountId = normalizeAccountId(config.accountId);
  const storage = config.storage ?? null;
  const legacyOwner = storage ? readOwnerTag(storage) : null;
  const base: FscpShadowSources = {
    accountId,
    legacyOwner,
    profile: null,
    profileSource: null,
    keyBackup: null,
    keyBackupSkipped: false,
  };

  if (legacyOwner !== null && legacyOwner !== accountId) {
    return { kind: "foreign-owner", sources: base };
  }

  const resolved = await resolveLegacyProfile(
    config.vault ?? null,
    storage,
    accountId,
  );
  if (resolved.kind === "malformed") {
    return { kind: "malformed", sources: base };
  }

  const password = typeof config.password === "string" ? config.password : "";
  let keyBackup: FscpShadowKeyBackupSource | null = null;
  let keyBackupSkipped = false;
  if (password.length > 0) {
    const load = config.loadKeyBackup ?? loadKeyBackupFromServer;
    try {
      keyBackup = await load(password);
    } catch {
      // Wrong password, corrupted KDF/AEAD, malformed payload, network: never write a partial
      // `fscp.keyBackup`, and never touch the server ciphertext (`legacy_state_migration.md` §3).
      keyBackup = null;
      keyBackupSkipped = true;
    }
    if (!keyBackup) keyBackupSkipped = true;
  }

  return {
    kind: "ok",
    sources: {
      ...base,
      profile: resolved.kind === "profile" ? resolved.record : null,
      profileSource: resolved.kind === "profile" ? resolved.source : null,
      keyBackup,
      keyBackupSkipped,
    },
  };
}

/** Owner tag as the planner compares it (`trim().toLowerCase()`). */
function readOwnerTag(storage: FscpLegacyStorage): string | null {
  const raw = storage.getItem(FSCP_LS_OWNER);
  if (raw === null) return null;
  const norm = normalizeOwnerNorm(raw);
  return norm.length > 0 ? norm : null;
}

/**
 * Default key-backup loader: `GET /api/messaging/e2e/key-backup`, then the existing
 * `parseKeyBackupPayload` + `decryptKeyBackup` path. Lazy imports keep the Argon2 worker, libsodium
 * and the API client out of any bundle that never runs the import with a password.
 */
async function loadKeyBackupFromServer(
  password: string,
): Promise<FscpShadowKeyBackupSource | null> {
  const [messaging, fscp] = await Promise.all([
    import("../messaging_api"),
    import("@flora/client-core/fscp"),
  ]);
  const raw = await messaging.msgGetKeyBackup();
  const payload = fscp.parseKeyBackupPayload(raw);
  const plaintext = await fscp.decryptKeyBackup(payload, password);
  return { payload, plaintext };
}

/**
 * Load and instantiate the `fscp` wasm artifact.
 *
 * Returns `null` outside a browser or when the artifact is absent/fails; the driver then reports
 * `wasm-unavailable` and leaves every source alone. `webpackIgnore` keeps the URL out of the
 * bundle: the file is served from `public/` as-is.
 */
export async function loadFscpShadowWasm(): Promise<FscpShadowWasm | null> {
  if (typeof window === "undefined") return null;
  try {
    const modulePath: string = FSCP_SHADOW_WASM_MODULE_PATH;
    const glue = (await import(/* webpackIgnore: true */ modulePath)) as FscpShadowWasmGlue;
    await glue.default();
    const dryRun = glue.dryRunProductionImport;
    return {
      planShadowImport: (inputJson) => glue.planShadowImport(inputJson),
      applyShadowImport: (inputJson) => glue.applyShadowImport(inputJson),
      dryRunProductionImport:
        typeof dryRun === "function" ? (inputJson) => dryRun(inputJson) : undefined,
    };
  } catch {
    return null;
  }
}

/** Shape of the wasm-bindgen glue module; `default` instantiates the module. */
type FscpShadowWasmGlue = {
  default: (input?: string | URL) => Promise<unknown>;
  planShadowImport: (inputJson: string) => string;
  applyShadowImport: (inputJson: string) => Promise<string>;
  dryRunProductionImport?: (inputJson: string) => Promise<string>;
};

/** Take the dedicated import Web Lock; without Web Locks the run continues unserialized. */
async function withFscpShadowImportLock<T>(run: () => Promise<T>): Promise<T> {
  const locks = typeof navigator === "undefined" ? undefined : navigator.locks;
  if (!locks || typeof locks.request !== "function") return run();
  return locks.request(FSCP_SHADOW_IMPORT_LOCK, run);
}

/**
 * Run the shadow import once.
 *
 * Idempotent: the marker short-circuits a completed run (`already-done`), and a torn run is
 * completed by re-running — the Rust writer decides per kind by `migration_id`, so a repeated run
 * reports the earlier kinds as `alreadyImported`. Nothing here wipes a legacy source.
 */
export async function runFscpShadowImport(
  config: FscpShadowImportConfig,
): Promise<FscpShadowImportOutcome> {
  const accountId = normalizeAccountId(config.accountId);
  if (!isFscpShadowImportEnabled(config.flag)) {
    return { ...emptyOutcome("disabled"), reason: "flag-off" };
  }
  if (accountId.length === 0) {
    return { ...emptyOutcome("skipped"), reason: "invalid-account" };
  }

  const storage = config.storage ?? defaultLocalStorage();
  const marker = storage ? readFscpShadowImportMarker(storage, accountId) : null;
  if (marker?.status === "done") return alreadyDoneOutcome(marker);

  const withLock = config.withLock ?? withFscpShadowImportLock;
  return withLock(async () => {
    // Re-read under the lock: the other tab may have finished while this one waited.
    const locked = storage ? readFscpShadowImportMarker(storage, accountId) : null;
    if (locked?.status === "done") return alreadyDoneOutcome(locked);
    return runLocked(config, accountId, storage);
  });
}

async function runLocked(
  config: FscpShadowImportConfig,
  accountId: string,
  storage: FscpLegacyStorage | null,
): Promise<FscpShadowImportOutcome> {
  const collected = await collectFscpShadowSources({
    accountId,
    storage,
    vault: config.vault === undefined ? getDefaultFscpSealedVault() : config.vault,
    password: config.password ?? null,
    loadKeyBackup: config.loadKeyBackup,
  });

  if (collected.kind === "foreign-owner") {
    // Another account owns the legacy material: leave it for that owner's import.
    return { ...emptyOutcome("skipped"), reason: "foreign-owner" };
  }

  const sources = collected.sources;
  if (collected.kind === "malformed") {
    const outcome: FscpShadowImportOutcome = {
      ...emptyOutcome("failed"),
      keyBackupSkipped: sources.keyBackupSkipped,
      error: "malformed-profile",
    };
    writeMarker(storage, accountId, outcome, config.now);
    return outcome;
  }

  if (sources.profile === null && sources.keyBackup === null) {
    return { ...emptyOutcome("skipped"), reason: "no-sources" };
  }

  const loadWasm = config.loadWasm ?? loadFscpShadowWasm;
  const wasm = await loadWasm();
  if (!wasm) {
    const outcome: FscpShadowImportOutcome = {
      ...emptyOutcome("failed"),
      keyBackupSkipped: sources.keyBackupSkipped,
      error: "wasm-unavailable",
    };
    writeMarker(storage, accountId, outcome, config.now);
    return outcome;
  }

  const inputJson = JSON.stringify(buildFscpShadowImportInput(sources));

  let kinds: string[];
  let migrationId: string;
  try {
    const plan = parseFscpShadowPlan(wasm.planShadowImport(inputJson));
    kinds = plan.kinds;
    migrationId = plan.migrationId;
  } catch {
    const outcome: FscpShadowImportOutcome = {
      ...emptyOutcome("failed"),
      keyBackupSkipped: sources.keyBackupSkipped,
      error: "planner-failed",
    };
    writeMarker(storage, accountId, outcome, config.now);
    return outcome;
  }

  let applied: { written: string[]; alreadyImported: string[] };
  try {
    applied = parseFscpShadowApplied(await wasm.applyShadowImport(inputJson));
  } catch {
    const outcome: FscpShadowImportOutcome = {
      ...emptyOutcome("failed"),
      kinds,
      migrationId,
      keyBackupSkipped: sources.keyBackupSkipped,
      error: "apply-failed",
    };
    writeMarker(storage, accountId, outcome, config.now);
    return outcome;
  }

  const status = sources.keyBackupSkipped ? "partial" : "done";
  const outcome: FscpShadowImportOutcome = {
    status,
    reason: null,
    written: applied.written,
    alreadyImported: applied.alreadyImported,
    kinds,
    migrationId,
    keyBackupSkipped: sources.keyBackupSkipped,
    error: null,
  };
  writeMarker(storage, accountId, outcome, config.now);
  return outcome;
}

/** Discard the whole shadow namespace (rollback path `W2c1a`; production state and legacy stay). */
export async function discardFscpShadowImport(
  accountId: string,
  storage: FscpLegacyStorage | null = defaultLocalStorage(),
): Promise<{ removed: number }> {
  const id = normalizeAccountId(accountId);
  if (storage) {
    try {
      storage.removeItem(fscpShadowMarkerKey(id));
    } catch {
      // blocked storage: the namespace removal below is what matters.
    }
  }
  if (id.length === 0) return { removed: 0 };
  const prefix = `${FSCP_SHADOW_PROFILE_ID}\u0000`;
  let removed = 0;
  for (const storeName of STATE_DB_STORES) {
    removed += await deleteIndexedDbKeysWithPrefix(storeName, prefix);
  }
  return { removed };
}

function emptyOutcome(status: FscpShadowImportStatus): FscpShadowImportOutcome {
  return {
    status,
    reason: null,
    written: [],
    alreadyImported: [],
    kinds: [],
    migrationId: null,
    keyBackupSkipped: false,
    error: null,
  };
}

function alreadyDoneOutcome(marker: FscpShadowImportMarker): FscpShadowImportOutcome {
  return {
    status: "already-done",
    reason: null,
    written: [],
    alreadyImported: [...marker.kinds],
    kinds: [...marker.kinds],
    migrationId: marker.migrationId,
    keyBackupSkipped: marker.status === "partial",
    error: null,
  };
}

function writeMarker(
  storage: FscpLegacyStorage | null,
  accountId: string,
  outcome: FscpShadowImportOutcome,
  now: (() => Date) | undefined,
): void {
  if (outcome.status !== "done" && outcome.status !== "partial" && outcome.status !== "failed") {
    return;
  }
  writeFscpShadowImportMarker(storage, accountId, {
    status: outcome.status,
    migrationId: outcome.migrationId ?? "",
    kinds: outcome.kinds,
    date: (now ?? (() => new Date()))().toISOString(),
  });
}

/** The planner output, reduced to what the marker and the rehearsal need. */
export function parseFscpShadowPlan(raw: string): { kinds: string[]; migrationId: string } {
  const parsed: unknown = JSON.parse(raw);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("shadow plan is not an object");
  }
  const steps = (parsed as Record<string, unknown>).steps;
  if (!Array.isArray(steps) || steps.length === 0) {
    throw new Error("shadow plan has no steps");
  }
  const kinds: string[] = [];
  let migrationId: string | null = null;
  for (const step of steps) {
    if (!step || typeof step !== "object" || Array.isArray(step)) {
      throw new Error("shadow plan step is not an object");
    }
    const record = step as Record<string, unknown>;
    if (typeof record.kind !== "string" || record.kind.length === 0) {
      throw new Error("shadow plan step has no kind");
    }
    if (typeof record.migrationId !== "string" || record.migrationId.length === 0) {
      throw new Error("shadow plan step has no migration id");
    }
    kinds.push(record.kind);
    migrationId ??= record.migrationId;
  }
  if (migrationId === null) throw new Error("shadow plan has no migration id");
  return { kinds, migrationId };
}

/** The writer output, reduced to two kind lists. */
function parseFscpShadowApplied(raw: string): { written: string[]; alreadyImported: string[] } {
  const parsed: unknown = JSON.parse(raw);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("shadow import result is not an object");
  }
  const record = parsed as Record<string, unknown>;
  return {
    written: readFscpKindList(record.written),
    alreadyImported: readFscpKindList(record.alreadyImported),
  };
}

/** Validate a kind list of a wasm result; throws on anything but strings. */
export function readFscpKindList(value: unknown): string[] {
  if (!Array.isArray(value)) throw new Error("shadow import result list is not an array");
  const kinds = value.filter((kind): kind is string => typeof kind === "string");
  if (kinds.length !== value.length) throw new Error("shadow import result list is not strings");
  return kinds;
}

function defaultLocalStorage(): FscpLegacyStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** The browser `localStorage`, or `null` outside a browser (SSR, tests). */
export function fscpDefaultLocalStorage(): FscpLegacyStorage | null {
  return defaultLocalStorage();
}

/**
 * Delete every key that starts with `prefix` from one object store.
 *
 * Two transactions: IndexedDB auto-commits when control returns to the event loop after an
 * `await`, so the read of the key list cannot share a transaction with the deletes.
 */
async function deleteIndexedDbKeysWithPrefix(storeName: string, prefix: string): Promise<number> {
  if (typeof indexedDB === "undefined") return 0;
  const db = await openStateDb();
  if (!db) return 0;
  try {
    if (!db.objectStoreNames.contains(storeName)) return 0;

    const keys = await new Promise<IDBValidKey[]>((resolve, reject) => {
      const transaction = db.transaction(storeName, "readonly");
      const request = transaction.objectStore(storeName).getAllKeys();
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });

    const doomed = keys.filter(
      (key): key is string => typeof key === "string" && key.startsWith(prefix),
    );
    if (doomed.length === 0) return 0;

    await new Promise<void>((resolve, reject) => {
      const transaction = db.transaction(storeName, "readwrite");
      const store = transaction.objectStore(storeName);
      for (const key of doomed) store.delete(key);
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
    return doomed.length;
  } catch {
    return 0;
  } finally {
    db.close();
  }
}

/**
 * Open the state database, creating the missing object stores on a fresh or older origin.
 *
 * The version/handler match `open_state_db` in `flora-client-web`; the creation is additive, so a
 * version-1 database keeps its envelopes and key handles when the schema reaches version 2.
 */
function openStateDb(): Promise<IDBDatabase | null> {
  return new Promise((resolve) => {
    try {
      const request = indexedDB.open(STATE_DB_NAME, STATE_DB_VERSION);
      request.onupgradeneeded = () => {
        const db = request.result;
        for (const storeName of STATE_DB_STORES) {
          if (!db.objectStoreNames.contains(storeName)) db.createObjectStore(storeName);
        }
      };
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => resolve(null);
      request.onblocked = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}
