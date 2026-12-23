/**
 * Password-bound v2 key backup re-sealing on mobile.
 *
 * The account password is the v2 backup passphrase: after a password change the server backup
 * must be re-sealed from the old password to the new one so a future login can restore history.
 * Rotation replaces only the seal of the stored ciphertext and needs no local device material.
 * Passwords stay in caller memory; nothing is logged or returned in an error text.
 */

import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";

export type V2MobileKeyBackupReencryptOutcome = "rotated" | "missing" | "skipped";

export type V2MobileKeyBackupPasswordDeps = Readonly<{
  /** Lazy host getter; defaults to the Expo runtime binding. */
  host?: () => FscpV2Host | null;
  updatedAt?: () => string;
}>;

async function resolveHost(deps: V2MobileKeyBackupPasswordDeps): Promise<(() => FscpV2Host | null) | null> {
  if (deps.host !== undefined) return deps.host;
  const { floraV2Runtime } = await import("./v2_runtime_expo");
  return () => floraV2Runtime.host();
}

function hostedRotateFailure(): Error {
  return new Error("flora-client-ffi: v2 key backup passphrase rotation was rejected");
}

/**
 * Re-seal the stored server key backup from `oldPassword` to `newPassword` after a password change.
 *
 * Returns `skipped` for blank inputs or an unavailable host, `missing` when the server holds no
 * backup record and `rotated` when the new seal was accepted. A rejected outcome or a transport
 * failure throws so the caller can warn that the backup still uses the old password.
 */
export async function reencryptV2BackupForPasswordChange(
  ownerUserUuid: string,
  oldPassword: string,
  newPassword: string,
  deps: V2MobileKeyBackupPasswordDeps = {},
): Promise<V2MobileKeyBackupReencryptOutcome> {
  const owner = typeof ownerUserUuid === "string" ? ownerUserUuid.trim() : "";
  if (!owner || oldPassword.trim().length === 0 || newPassword.trim().length === 0) {
    return "skipped";
  }
  const getHost = await resolveHost(deps);
  if (getHost === null) return "skipped";
  const host = getHost();
  if (host === null) return "skipped";
  const updatedAt = (deps.updatedAt ?? (() => new Date().toISOString()))();
  const outcome = await host.rotateKeyBackupPassphrase({
    ownerUserUuid: owner,
    oldPassword,
    newPassword,
    updatedAt,
  });
  if (outcome.status === "rotated") return "rotated";
  if (outcome.status === "missing") return "missing";
  throw hostedRotateFailure();
}
