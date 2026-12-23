/**
 * Password-bound v2 key backup maintenance on the web.
 *
 * The account password is the v2 backup passphrase: a device that proves the password can open
 * the stored key backup and restore the old encrypted history. These helpers keep the server
 * record in sync when the password changes and migrate legacy records sealed under the retired
 * random client-only passphrase.
 *
 * Re-sealing needs only the stored ciphertext and both passphrases, so it also works on a device
 * without local device material. Passwords stay in caller memory; nothing is logged or returned in
 * an error text.
 */

import type { FscpV2Facade } from "@flora/client-core/fscp/v2";
import { createWebFscpTransport } from "./transport";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import { getV2Facade } from "./v2_facade";
import { clearV2BackupPassphrase, loadV2BackupPassphrase } from "./v2_backup_passphrase";

export type V2BackupReencryptOutcome = "resealed" | "missing" | "skipped";

type BackupFacade = Pick<FscpV2Facade, "setTransport" | "rotateKeyBackupPassphrase">;

export type V2KeyBackupPasswordDeps = Readonly<{
  getFacade?: (ownerUserUuid: string) => Promise<BackupFacade>;
  installTransport?: (facade: BackupFacade) => void;
  loadLegacyPassphrase?: (ownerUserUuid: string) => Promise<string | null>;
  clearLegacyPassphrase?: (ownerUserUuid: string) => Promise<void>;
  updatedAt?: () => string;
}>;

type ResolvedDeps = Readonly<{
  getFacade: (ownerUserUuid: string) => Promise<BackupFacade>;
  installTransport: (facade: BackupFacade) => void;
  loadLegacyPassphrase: (ownerUserUuid: string) => Promise<string | null>;
  clearLegacyPassphrase: (ownerUserUuid: string) => Promise<void>;
  updatedAt: () => string;
}>;

function resolveDeps(deps: V2KeyBackupPasswordDeps): ResolvedDeps {
  return {
    getFacade: deps.getFacade ?? ((owner) => getV2Facade(owner)),
    installTransport:
      deps.installTransport ??
      ((facade) =>
        facade.setTransport(
          createWebFscpTransport(undefined, { deviceUuid: getOrCreateV2DeviceUuid }),
        )),
    loadLegacyPassphrase: deps.loadLegacyPassphrase ?? ((owner) => loadV2BackupPassphrase(owner)),
    clearLegacyPassphrase:
      deps.clearLegacyPassphrase ?? ((owner) => clearV2BackupPassphrase(owner)),
    updatedAt: deps.updatedAt ?? (() => new Date().toISOString()),
  };
}

async function rotateBackup(
  facade: BackupFacade,
  oldPassword: string,
  newPassword: string,
  updatedAt: string,
): Promise<"resealed" | "missing"> {
  const revision = await facade.rotateKeyBackupPassphrase({
    oldPassword,
    newPassword,
    updatedAt,
  });
  return revision === null ? "missing" : "resealed";
}

async function clearLegacyQuietly(deps: ResolvedDeps, ownerUserUuid: string): Promise<void> {
  await deps.clearLegacyPassphrase(ownerUserUuid).catch(() => undefined);
}

/**
 * Re-seal the server key backup from `oldPassword` to `newPassword` after a password change.
 *
 * A device without local v2 material still re-seals: opening the stored ciphertext proves the old
 * password and needs no device keys. When the record is still sealed under the retired legacy
 * vault passphrase, the stored legacy value is used as the opening passphrase instead.
 */
export async function reencryptV2BackupForPasswordChange(
  ownerUserUuid: string,
  oldPassword: string,
  newPassword: string,
  deps: V2KeyBackupPasswordDeps = {},
): Promise<V2BackupReencryptOutcome> {
  if (
    !ownerUserUuid.trim() ||
    oldPassword.trim().length === 0 ||
    newPassword.trim().length === 0
  ) {
    return "skipped";
  }
  const resolved = resolveDeps(deps);
  const facade = await resolved.getFacade(ownerUserUuid);
  resolved.installTransport(facade);
  const updatedAt = resolved.updatedAt();
  try {
    const outcome = await rotateBackup(facade, oldPassword, newPassword, updatedAt);
    await clearLegacyQuietly(resolved, ownerUserUuid);
    return outcome;
  } catch (currentError) {
    const legacy = await resolved.loadLegacyPassphrase(ownerUserUuid).catch(() => null);
    if (legacy === null || legacy === oldPassword) throw currentError;
    try {
      const outcome = await rotateBackup(facade, legacy, newPassword, updatedAt);
      await clearLegacyQuietly(resolved, ownerUserUuid);
      return outcome;
    } catch {
      throw currentError;
    }
  }
}

/**
 * Migrate a legacy backup sealed under the old random vault passphrase to the account password.
 *
 * Runs best-effort after login. A failure leaves the old passphrase in the vault so the next login
 * retries; a successful rotation or an absent server record clears it.
 */
export async function migrateLegacyV2BackupPassphrase(
  ownerUserUuid: string,
  accountPassword: string,
  deps: V2KeyBackupPasswordDeps = {},
): Promise<V2BackupReencryptOutcome> {
  if (!ownerUserUuid.trim() || accountPassword.trim().length === 0) return "skipped";
  const resolved = resolveDeps(deps);
  const legacy = await resolved.loadLegacyPassphrase(ownerUserUuid).catch(() => null);
  if (legacy === null) return "skipped";
  if (legacy === accountPassword) {
    await clearLegacyQuietly(resolved, ownerUserUuid);
    return "skipped";
  }
  try {
    const facade = await resolved.getFacade(ownerUserUuid);
    resolved.installTransport(facade);
    const outcome = await rotateBackup(facade, legacy, accountPassword, resolved.updatedAt());
    await clearLegacyQuietly(resolved, ownerUserUuid);
    return outcome;
  } catch {
    return "skipped";
  }
}
