/**
 * Legacy random FCS-2 backup passphrase stored in the sealed vault.
 *
 * New backups are sealed under the account password, so this module only keeps the pre-migration
 * random passphrase available for re-sealing old records and clearing the marker on profile reset.
 * The value never leaves the browser. Account password is the passphrase now (D72/D40 amendment).
 */

import { normalizeOwnerNorm } from "./legacy_sources";
import {
  getDefaultFscpSealedVault,
  openVaultSecret,
  sealVaultSecret,
  type FscpSealedVault,
} from "./sealed_vault";

/** Reserved key prefix inside the vault's profiles store; never collides with an owner norm. */
export const V2_BACKUP_PASSPHRASE_KEY_PREFIX = "v2-backup-passphrase:";

/** 32 random bytes encoded as unpadded base64url (43 characters). */
const V2_BACKUP_PASSPHRASE_BYTES = 32;

const V2_BACKUP_PASSPHRASE_AAD_PREFIX = "flora.fscp.v2.backup-passphrase.v1|";

function passphraseStorageKey(ownerNorm: string): string {
  return `${V2_BACKUP_PASSPHRASE_KEY_PREFIX}${ownerNorm}`;
}

function passphraseAad(ownerNorm: string): string {
  return `${V2_BACKUP_PASSPHRASE_AAD_PREFIX}${ownerNorm}`;
}

function toBase64Url(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

/** Generate a fresh legacy backup passphrase from WebCrypto CSPRNG (migration/tests only). */
export function generateV2BackupPassphrase(
  fillRandom: (bytes: Uint8Array) => void = (bytes) => {
    globalThis.crypto.getRandomValues(bytes);
  },
): string {
  const bytes = new Uint8Array(V2_BACKUP_PASSPHRASE_BYTES);
  fillRandom(bytes);
  return toBase64Url(bytes);
}

export type V2BackupPassphraseDeps = Readonly<{
  vault?: FscpSealedVault;
  generate?: () => string;
}>;

/** Load the sealed backup passphrase of `ownerUserUuid`, or `null` when absent/unreadable. */
export async function loadV2BackupPassphrase(
  ownerUserUuid: string,
  deps: V2BackupPassphraseDeps = {},
): Promise<string | null> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return null;
  const vault = deps.vault ?? getDefaultFscpSealedVault();
  try {
    const blob = await vault.getSealed(passphraseStorageKey(owner));
    if (blob === null) return null;
    const wrapKey = await vault.ensureWrapKey();
    const secret = await openVaultSecret(wrapKey, passphraseAad(owner), blob);
    return secret !== null && secret.trim().length > 0 ? secret : null;
  } catch {
    return null;
  }
}

/** Seal and store the backup passphrase of `ownerUserUuid`; `putSealed` failure rejects the call. */
export async function storeV2BackupPassphrase(
  ownerUserUuid: string,
  passphrase: string,
  deps: V2BackupPassphraseDeps = {},
): Promise<void> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) throw new Error("FSCP backup passphrase: owner is required.");
  if (passphrase.trim().length === 0) {
    throw new Error("FSCP backup passphrase: passphrase is required.");
  }
  const vault = deps.vault ?? getDefaultFscpSealedVault();
  const wrapKey = await vault.ensureWrapKey();
  const blob = await sealVaultSecret(wrapKey, passphraseAad(owner), passphrase);
  await vault.putSealed(passphraseStorageKey(owner), blob);
}

/** Remove a stored backup passphrase of `ownerUserUuid` (explicit device/profile reset only). */
export async function clearV2BackupPassphrase(
  ownerUserUuid: string,
  deps: V2BackupPassphraseDeps = {},
): Promise<void> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  const vault = deps.vault ?? getDefaultFscpSealedVault();
  await vault.deleteSealed(passphraseStorageKey(owner));
}

/**
 * Return the stored backup passphrase or generate and seal a fresh one.
 *
 * The generated value is persisted before it is returned, so a bootstrap request never seals its
 * backup under a passphrase the browser failed to retain.
 */
export async function getOrCreateV2BackupPassphrase(
  ownerUserUuid: string,
  deps: V2BackupPassphraseDeps = {},
): Promise<string> {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) throw new Error("FSCP backup passphrase: owner is required.");
  const existing = await loadV2BackupPassphrase(owner, deps);
  if (existing !== null) return existing;
  const passphrase = (deps.generate ?? generateV2BackupPassphrase)();
  if (passphrase.trim().length === 0) {
    throw new Error("FSCP backup passphrase: generator returned an empty value.");
  }
  await storeV2BackupPassphrase(owner, passphrase, deps);
  return passphrase;
}
