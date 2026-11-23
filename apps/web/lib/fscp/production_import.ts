/**
 * Production-import dry run (`W2c2` rehearsal, `P3-4b`).
 *
 * The production import is gated behind the keyring/meta MAC and `FscpEpochCheck`
 * (`client_state_envelope.md` §6/§7). Until that gate opens, the client only *rehearses* it: this
 * driver reads the same legacy sources as the shadow import, asks the Rust planner for the plan
 * against the **production** namespace and reports what the import would write.
 *
 * Guarantees of this path:
 *
 * - no envelope, keyring record or import marker is written — the Rust half borrows the store, and
 *   this module writes nothing at all;
 * - the production namespace is `social.web.v1`; the shadow namespace is never read here, because
 *   `profileId` is part of every IndexedDB key;
 * - legacy sources stay intact (`W2c2` owns the cleanup, `legacy_state_migration.md` §2.3);
 * - a stale artifact without `dryRunProductionImport` is reported as `wasm-unavailable`, never
 *   silently skipped.
 */

import type { FscpLegacyStorage } from "./legacy_sources";
import { getDefaultFscpSealedVault, type FscpSealedVault } from "./sealed_vault";
import {
  buildFscpShadowImportInput,
  collectFscpShadowSources,
  fscpDefaultLocalStorage,
  loadFscpShadowWasm,
  normalizeAccountId,
  parseFscpShadowPlan,
  readFscpKindList,
  type FscpShadowKeyBackupLoader,
  type FscpShadowWasm,
} from "./shadow_import";

/** Production namespace of the Social web origin (`legacy_state_migration.md` §2.1). */
export const FSCP_PRODUCTION_PROFILE_ID = "social.web.v1";

/** Terminal state of one rehearsal. */
export type FscpProductionDryRunStatus = "dry-run" | "skipped" | "failed";

/** Why a rehearsal read nothing. */
export type FscpProductionDryRunSkipReason =
  | "invalid-account"
  | "foreign-owner"
  | "no-sources";

/** Machine-readable failure code; never carries source material. */
export type FscpProductionDryRunErrorCode =
  | "malformed-profile"
  | "wasm-unavailable"
  | "planner-failed"
  | "dry-run-failed";

/** Result of one rehearsal, safe to surface in UI/telemetry. */
export type FscpProductionDryRunOutcome = {
  status: FscpProductionDryRunStatus;
  reason: FscpProductionDryRunSkipReason | null;
  /** Kinds the production import would write. */
  wouldWrite: string[];
  /** Kinds that already hold a production envelope and would be left alone. */
  alreadyPresent: string[];
  /** Every kind the plan covers, in plan order. */
  kinds: string[];
  error: FscpProductionDryRunErrorCode | null;
};

/** Everything a rehearsal may vary; every field has a production default. */
export type FscpProductionDryRunConfig = {
  /** `userUuid` of the server session (never the localStorage owner tag). */
  accountId: string;
  /** Unlock password, when it is still in memory; without it the key backup is skipped. */
  password?: string | null;
  /** `localStorage` override (tests only). */
  storage?: FscpLegacyStorage | null;
  /** Sealed vault override (tests only). */
  vault?: FscpSealedVault | null;
  /** wasm loader override. */
  loadWasm?: () => Promise<FscpShadowWasm | null>;
  /** Key-backup source override; the default performs the real server round-trip. */
  loadKeyBackup?: FscpShadowKeyBackupLoader;
};

/**
 * Rehearse the production import once.
 *
 * Read-only end to end: no envelope, no keyring record, no marker, no legacy wipe. The result says
 * what the gated `W2c2` import would do; enabling the write itself is outside this slice.
 */
export async function dryRunFscpProductionImport(
  config: FscpProductionDryRunConfig,
): Promise<FscpProductionDryRunOutcome> {
  const accountId = normalizeAccountId(config.accountId);
  if (accountId.length === 0) {
    return { ...emptyOutcome("skipped"), reason: "invalid-account" };
  }

  const collected = await collectFscpShadowSources({
    accountId,
    storage: config.storage === undefined ? fscpDefaultLocalStorage() : config.storage,
    vault: config.vault === undefined ? getDefaultFscpSealedVault() : config.vault,
    password: config.password ?? null,
    loadKeyBackup: config.loadKeyBackup,
  });

  if (collected.kind === "foreign-owner") {
    return { ...emptyOutcome("skipped"), reason: "foreign-owner" };
  }
  if (collected.kind === "malformed") {
    return { ...emptyOutcome("failed"), error: "malformed-profile" };
  }

  const sources = collected.sources;
  if (sources.profile === null && sources.keyBackup === null) {
    return { ...emptyOutcome("skipped"), reason: "no-sources" };
  }

  const loadWasm = config.loadWasm ?? loadFscpShadowWasm;
  const wasm = await loadWasm();
  if (!wasm?.dryRunProductionImport) {
    return { ...emptyOutcome("failed"), error: "wasm-unavailable" };
  }

  const inputJson = JSON.stringify(
    buildFscpShadowImportInput(sources, FSCP_PRODUCTION_PROFILE_ID),
  );

  let kinds: string[];
  try {
    kinds = parseFscpShadowPlan(wasm.planShadowImport(inputJson)).kinds;
  } catch {
    return { ...emptyOutcome("failed"), error: "planner-failed" };
  }

  let report: ProductionDryRunReport;
  try {
    report = parseProductionDryRunResult(
      await wasm.dryRunProductionImport(inputJson),
      accountId,
    );
  } catch {
    return { ...emptyOutcome("failed"), kinds, error: "dry-run-failed" };
  }

  // The plan and the rehearsal must describe the same kinds; a mismatch means a stale or foreign
  // artifact, and a rehearsal that guesses is worse than a failed one.
  const accounted = [...report.wouldWrite, ...report.alreadyPresent];
  if (
    accounted.length !== kinds.length ||
    !kinds.every((kind) => accounted.includes(kind))
  ) {
    return { ...emptyOutcome("failed"), kinds, error: "dry-run-failed" };
  }

  return {
    status: "dry-run",
    reason: null,
    wouldWrite: report.wouldWrite,
    alreadyPresent: report.alreadyPresent,
    kinds,
    error: null,
  };
}

/** What the wasm rehearsal reported, after the identity echo has been checked. */
type ProductionDryRunReport = {
  wouldWrite: string[];
  alreadyPresent: string[];
};

/** Validate the wasm output and its identity echo (`accountId`, `profileId`). */
function parseProductionDryRunResult(
  raw: string,
  accountId: string,
): ProductionDryRunReport {
  const parsed: unknown = JSON.parse(raw);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("dry-run result is not an object");
  }
  const record = parsed as Record<string, unknown>;
  if (record.accountId !== accountId) throw new Error("dry-run account echo mismatch");
  if (record.profileId !== FSCP_PRODUCTION_PROFILE_ID) {
    throw new Error("dry-run profile echo mismatch");
  }
  return {
    wouldWrite: readFscpKindList(record.wouldWrite),
    alreadyPresent: readFscpKindList(record.alreadyPresent),
  };
}

function emptyOutcome(status: FscpProductionDryRunStatus): FscpProductionDryRunOutcome {
  return {
    status,
    reason: null,
    wouldWrite: [],
    alreadyPresent: [],
    kinds: [],
    error: null,
  };
}
