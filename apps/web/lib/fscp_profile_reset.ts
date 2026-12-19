/**
 * Transitional FSCP local-state reset (`P6-3a` non-chat facade slice).
 *
 * Until the legacy vault is retired, deleting keys on this device has to clear three copies:
 *
 * - the sealed wasm facade profile (`profileClear`), a derived copy of the record;
 * - the legacy sealed vault plus its per-owner plaintext `localStorage` key;
 * - the legacy flat `localStorage` keys of the pre-profile layout.
 *
 * The legacy wipe is the primary copy and stays unconditional: a stale wasm artifact must not keep
 * the keys the user asked to delete. A facade failure is rethrown after the vault is gone, exactly
 * like the chat wipe path. No FSCP crypto is imported here; both stores own their own sealing.
 */

import { clearFacadeProfile } from "./fscp/facade";
import {
  FSCP_LS_AGREEMENT,
  FSCP_LS_DEVICE,
  FSCP_LS_OWNER,
  FSCP_LS_SIGNING,
  normalizeOwnerNorm,
} from "./fscp/legacy_sources";
import { webFscpKeyStorage } from "./fscp/storage";
import { clearV2BackupPassphrase } from "./fscp/v2_backup_passphrase";

/** Remove the legacy flat keys of the pre-profile layout (migration leftovers). */
export function clearFscpLegacyFlatKeys(): void {
  if (typeof localStorage === "undefined") return;
  localStorage.removeItem(FSCP_LS_AGREEMENT);
  localStorage.removeItem(FSCP_LS_SIGNING);
  localStorage.removeItem(FSCP_LS_DEVICE);
  localStorage.removeItem(FSCP_LS_OWNER);
}

/**
 * Wipe one account's FSCP profile from this device (sealed facade copy + legacy vault + flat keys).
 *
 * A foreign or corrupt facade document is not this account's copy; `clearFscpProfile` ignores it,
 * and the legacy wipe still runs.
 */
export async function resetFscpLocalProfile(ownerUserUuid: string): Promise<void> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  let facadeError: unknown = null;
  try {
    await clearFacadeProfile(owner);
  } catch (error) {
    facadeError = error;
  }
  await webFscpKeyStorage.clearProfile(owner);
  try {
    await clearV2BackupPassphrase(owner);
  } catch {
    // Best-effort: the vault may be unavailable; the profile wipe still runs.
  }
  clearFscpLegacyFlatKeys();
  if (facadeError !== null) throw facadeError;
}
