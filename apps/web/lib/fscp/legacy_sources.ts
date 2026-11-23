/**
 * Read-only view of the legacy FSCP sources (`legacy_state_migration.md` §1).
 *
 * Two consumers share these parsers:
 *
 * - `storage.ts` — the legacy *migrating* reader; it keeps its own wipe side effects (plaintext
 *   LS removed after the sealed copy lands, orphan flat keys cleared);
 * - the shadow-import driver (`shadow_import.ts`) — must see exactly the same source precedence
 *   but must not mutate anything: `W2c1a` keeps every legacy source intact until the production
 *   readback in `W2c2` (`legacy_state_migration.md` §2.3).
 *
 * Nothing here touches the sealed vault; that read needs WebCrypto and lives in `shadow_import.ts`.
 */

import type { FscpProfileRecord } from "@flora/client-core/fscp";

/** Prefix of the per-owner plaintext profile key. */
export const FSCP_LS_PROFILE_PREFIX = "flora.fscp.profile.v1.";
/** Legacy flat agreement key (pre-profile layout). */
export const FSCP_LS_AGREEMENT = "flora.fscp.agreementPrivateB64";
/** Legacy flat signing key (pre-profile layout). */
export const FSCP_LS_SIGNING = "flora.fscp.signingPrivateB64";
/** Legacy flat server device id (pre-profile layout). */
export const FSCP_LS_DEVICE = "flora.fscp.deviceUuidFromServer";
/** Owner tag of the legacy material (`trim().toLowerCase()` form is compared). */
export const FSCP_LS_OWNER = "flora.fscp.ownerUserUuid";

/** The subset of `Storage` the FSCP sources need (a `Map`-backed fake satisfies it in tests). */
export type FscpLegacyStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** `ownerUserUuid.trim().toLowerCase()` — the actual rule of the legacy code and the AAD. */
export function normalizeOwnerNorm(raw: string): string {
  return raw.trim().toLowerCase();
}

/** `deviceUuidFromServer` rule: trimmed, empty is `null`. */
export function normalizeDeviceUuid(raw: string | null | undefined): string | null {
  return typeof raw === "string" && raw.trim().length > 0 ? raw.trim() : null;
}

/** Key of the per-owner plaintext profile record. */
export function fscpLsProfileKey(ownerNorm: string): string {
  return `${FSCP_LS_PROFILE_PREFIX}${ownerNorm}`;
}

/** Owner tag of the legacy material, normalized; `null` when absent or empty. */
export function readLegacyOwnerTag(storage: FscpLegacyStorage): string | null {
  const raw = storage.getItem(FSCP_LS_OWNER);
  if (raw === null) return null;
  const norm = normalizeOwnerNorm(raw);
  return norm.length > 0 ? norm : null;
}

/**
 * Parse a stored `FscpProfileRecord`: both private halves are required, short legacy names
 * (`ag`/`sg`/`dev`) are accepted. Returns `null` for anything unusable.
 */
export function parseLegacyProfileJson(raw: string): FscpProfileRecord | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
  const record = parsed as Record<string, unknown>;

  const agreementPrivateB64 = readString(record, "agreementPrivateB64", "ag");
  const signingPrivateB64 = readString(record, "signingPrivateB64", "sg");
  if (!agreementPrivateB64 || !signingPrivateB64) return null;

  return {
    agreementPrivateB64,
    signingPrivateB64,
    deviceUuidFromServer: normalizeDeviceUuid(
      readString(record, "deviceUuidFromServer", "dev"),
    ),
  };
}

/** Plaintext profile of `ownerNorm`, or `null` when the key is absent or unusable. */
export function readLegacyLsProfile(
  storage: FscpLegacyStorage,
  ownerNorm: string,
): FscpProfileRecord | null {
  const raw = storage.getItem(fscpLsProfileKey(ownerNorm));
  return raw === null ? null : parseLegacyProfileJson(raw);
}

/** The legacy flat material as stored, before any owner comparison. */
export type LegacyFlatMaterial = {
  agreementPrivateB64: string;
  signingPrivateB64: string;
  deviceUuidFromServer: string | null;
  /** Normalized owner tag; `null` when the flat keys carry none (orphans). */
  ownerTag: string | null;
};

/** Legacy flat keys; `null` unless both private halves are present. */
export function readLegacyFlatMaterial(storage: FscpLegacyStorage): LegacyFlatMaterial | null {
  const agreementPrivateB64 = storage.getItem(FSCP_LS_AGREEMENT);
  const signingPrivateB64 = storage.getItem(FSCP_LS_SIGNING);
  if (!agreementPrivateB64 || !signingPrivateB64) return null;

  return {
    agreementPrivateB64,
    signingPrivateB64,
    deviceUuidFromServer: normalizeDeviceUuid(storage.getItem(FSCP_LS_DEVICE)),
    ownerTag: readLegacyOwnerTag(storage),
  };
}

function readString(record: Record<string, unknown>, ...names: string[]): string | null {
  for (const name of names) {
    const value = record[name];
    if (typeof value === "string" && value.length > 0) return value;
  }
  return null;
}
