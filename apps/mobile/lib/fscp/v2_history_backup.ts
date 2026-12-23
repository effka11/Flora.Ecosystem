/**
 * Mobile singleton of the encrypted chat history backup session.
 *
 * Wiring only: the account password comes from the in-memory login handoff (never storage),
 * the derived history key material is cached in SecureStore, the device id is the MMKV-backed
 * v2 installation id, and HTTP goes through the authenticated client. Loading, capturing and
 * flushing are best-effort and never surface secrets.
 */

import { authFetch } from "@flora/client-core/api";
import {
  createHistoryBackupKeyMaterialV2,
  createV2HistoryBackupSession,
  rotateHistoryBackupPasswordV2,
  type FscpMessagePlaintext,
  type V2HistoryBackupSession,
} from "@flora/client-core/fscp";
import { peekV2AccountPassword } from "./v2_account_password_store";
import { getOrCreateStoredV2DeviceUuid } from "./v2_device_identity";
import { getV2EnrollmentPrimaryEpoch } from "./v2_enrollment_api";
import { getV2HistoryBackupKeyStore } from "./v2_history_backup_key_store";

let session: V2HistoryBackupSession | null = null;

export function getV2HistoryBackupSession(): V2HistoryBackupSession {
  if (session === null) {
    session = createV2HistoryBackupSession({
      getPassword: (owner) => peekV2AccountPassword(owner),
      getDeviceUuid: () => getOrCreateStoredV2DeviceUuid(),
      keyStore: getV2HistoryBackupKeyStore(),
      getPrimaryKeyEpochId: async (owner) => {
        try {
          const primary = await getV2EnrollmentPrimaryEpoch(owner, authFetch);
          if (!primary.ok) return null;
          return primary.primaryKeyEpochId?.trim() ?? null;
        } catch {
          return null;
        }
      },
      fetchImpl: authFetch,
    });
  }
  return session;
}

/** Drop the process-local history cache (logout / account switch / tests). */
export function forgetV2HistoryBackupSession(): void {
  session = null;
}

/** Replace the session in tests. */
export function setV2HistoryBackupSessionForTests(
  next: V2HistoryBackupSession | null,
): void {
  session = next;
}

/**
 * Load the account's encrypted history backup after the device became active.
 *
 * The cached key material opens the record even after the password handoff expired or the app
 * reloaded; a device without either key or password answers immediately without a request. Every
 * failure (untrusted device 403, missing record, network, storage) stays silent.
 */
export async function syncV2HistoryBackupForOwner(ownerUserUuid: string): Promise<void> {
  try {
    const owner = ownerUserUuid.trim().toLowerCase();
    if (!owner) return;
    await getV2HistoryBackupSession().sync(owner);
  } catch {
    // Best-effort by contract.
  }
}

/** Record one decrypted plaintext (own send or opened inbound) under its exact wire. */
export function captureV2HistoryBackupPlaintext(
  ownerUserUuid: string,
  wire: string,
  plaintext: unknown,
): void {
  try {
    getV2HistoryBackupSession().capture(ownerUserUuid, wire, plaintext);
  } catch {
    // Capture must never break rendering or sending.
  }
}

/**
 * Fallback read for a wire that cannot be decrypted locally: cached entry first, then one
 * throttled server sync when the password or cached key material is available.
 */
export async function lookupV2HistoryBackupPlaintext(
  ownerUserUuid: string,
  wire: string,
): Promise<FscpMessagePlaintext | null> {
  try {
    return await getV2HistoryBackupSession().lookupOrSync(ownerUserUuid, wire);
  } catch {
    return null;
  }
}

/** Re-seal the stored history from the old to the new account password after a password change. */
export async function rotateV2HistoryBackupForPasswordChange(
  ownerUserUuid: string,
  oldPassword: string,
  newPassword: string,
): Promise<"rotated" | "missing" | "skipped"> {
  if (
    !ownerUserUuid.trim() ||
    oldPassword.trim().length === 0 ||
    newPassword.trim().length === 0
  ) {
    return "skipped";
  }
  const result = await rotateHistoryBackupPasswordV2({
    ownerUserUuid,
    oldPassword,
    newPassword,
    deviceUuid: getOrCreateStoredV2DeviceUuid(),
    fetchImpl: authFetch,
  });
  if (result.status === "rotated") {
    await getV2HistoryBackupSession().rememberKey(ownerUserUuid, result.keyMaterial);
  } else {
    try {
      const material = await createHistoryBackupKeyMaterialV2({
        password: newPassword,
        ownerUserUuid,
      });
      await getV2HistoryBackupSession().rememberKey(ownerUserUuid, material);
    } catch {
      // A failed re-derivation only leaves the cache to the next login.
    }
  }
  return result.status;
}
