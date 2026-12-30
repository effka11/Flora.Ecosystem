/**
 * Transitional FSCP local-state reset (`P6-3a` non-chat facade slice).
 *
 * Until the legacy vault is retired, deleting keys on this device has to clear every copy:
 *
 * - the sealed wasm facade profile (`profileClear`), a derived copy of the record;
 * - the durable `fscp.v2` store (device material, sessions, replay records, own-send plaintext
 *   copies) together with the cached v2 handles and in-memory v2 caches;
 * - the derived history-backup key material sealed in its own IndexedDB vault;
 * - the legacy sealed vault plus its per-owner plaintext `localStorage` key;
 * - the legacy flat `localStorage` keys of the pre-profile layout.
 *
 * The legacy wipe is the primary copy and stays unconditional: a stale wasm artifact must not keep
 * the keys the user asked to delete. A facade failure is rethrown after the vault is gone, exactly
 * like the chat wipe path. No FSCP crypto is imported here; both stores own their own sealing.
 */

import { clearFacadeProfile, clearV2FacadeStore } from "./fscp/facade";
import { forgetV2SendSessions } from "./fscp/v2_send";
import { forgetV2HistoryBackupSession } from "./fscp/v2_history_backup";
import { getV2HistoryBackupKeyStore } from "./fscp/v2_history_backup_key_store";
import { clearV2AccountPassword } from "./fscp/v2_account_password_store";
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
 * Wipe one account's FSCP profile from this device (v1 facade copy + durable v2 store + in-memory
 * v2 caches + history-backup key material + legacy vault + flat keys).
 *
 * The v1 profile clear ignores a foreign or corrupt sealed document; that is not this account's
 * copy, and the legacy wipe still runs. A v1 or v2 facade failure is recorded, the remaining wipes
 * still run, and the first failure is rethrown at the end so the reset stays fail-closed.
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
  try {
    await clearV2FacadeStore();
  } catch (error) {
    if (facadeError === null) facadeError = error;
  }
  // In-memory v2 state binds to the deleted material: directed session cache, history-backup
  // session (cached plaintexts and pending entries), identity warnings (dropped by the clear) and
  // the account-password handoff.
  forgetV2SendSessions(owner);
  forgetV2HistoryBackupSession();
  clearV2AccountPassword(owner);
  await webFscpKeyStorage.clearProfile(owner);
  try {
    await clearV2BackupPassphrase(owner);
  } catch {
    // Best-effort: the vault may be unavailable; the profile wipe still runs.
  }
  try {
    await getV2HistoryBackupKeyStore().clear?.(owner);
  } catch {
    // Best-effort: an unavailable history-key vault must not block the profile wipe.
  }
  clearFscpLegacyFlatKeys();
  if (facadeError !== null) throw facadeError;
}
