import type { FscpKeyStorageAdapter, FscpProfileRecord } from "@flora/client-core/fscp";
import {
  FSCP_LS_AGREEMENT,
  FSCP_LS_DEVICE,
  FSCP_LS_OWNER,
  FSCP_LS_PROFILE_PREFIX,
  FSCP_LS_SIGNING,
  fscpLsProfileKey,
  parseLegacyProfileJson,
  readLegacyFlatMaterial,
} from "./legacy_sources";
import {
  getDefaultFscpSealedVault,
  loadUnsealedProfile,
  sealAndStoreProfile,
  type FscpSealedVault,
} from "./sealed_vault";

function clearLegacyFlatKeys(): void {
  if (typeof localStorage === "undefined") return;
  localStorage.removeItem(FSCP_LS_AGREEMENT);
  localStorage.removeItem(FSCP_LS_SIGNING);
  localStorage.removeItem(FSCP_LS_DEVICE);
  localStorage.removeItem(FSCP_LS_OWNER);
}

function wipeLocalStorageProfile(ownerNorm: string): void {
  if (typeof localStorage === "undefined") return;
  localStorage.removeItem(fscpLsProfileKey(ownerNorm));
}

function wipeAllLocalStorageProfiles(): void {
  if (typeof localStorage === "undefined") return;
  const toRemove: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const k = localStorage.key(i);
    if (k?.startsWith(FSCP_LS_PROFILE_PREFIX)) toRemove.push(k);
  }
  for (const k of toRemove) localStorage.removeItem(k);
  clearLegacyFlatKeys();
}

function readLsProfile(ownerNorm: string): FscpProfileRecord | null {
  if (typeof localStorage === "undefined") return null;
  const raw = localStorage.getItem(fscpLsProfileKey(ownerNorm));
  if (raw === null) return null;
  return parseLegacyProfileJson(raw);
}

/** Legacy flat keys → in-memory profile (does not write plaintext profile JSON). */
function readLegacyFlatProfile(currentOwnerNorm: string): FscpProfileRecord | null {
  if (typeof localStorage === "undefined") return null;
  const material = readLegacyFlatMaterial(localStorage);
  if (!material) return null;

  if (material.ownerTag !== null) {
    if (material.ownerTag !== currentOwnerNorm) {
      // Wrong owner for this resolve; leave flat keys for the matching owner migrate.
      return null;
    }
    return {
      agreementPrivateB64: material.agreementPrivateB64,
      signingPrivateB64: material.signingPrivateB64,
      deviceUuidFromServer: material.deviceUuidFromServer,
    };
  }

  // Orphan flat keys without owner tag — discard (same as pre-SEC-1 behavior).
  clearLegacyFlatKeys();
  return null;
}

function readPlaintextMigrationSource(ownerNorm: string): {
  record: FscpProfileRecord;
  fromLegacyFlat: boolean;
} | null {
  const fromLs = readLsProfile(ownerNorm);
  if (fromLs) return { record: fromLs, fromLegacyFlat: false };
  const fromLegacy = readLegacyFlatProfile(ownerNorm);
  if (fromLegacy) return { record: fromLegacy, fromLegacyFlat: true };
  return null;
}

async function migratePlaintextToVault(
  vault: FscpSealedVault,
  ownerNorm: string,
  source: { record: FscpProfileRecord; fromLegacyFlat: boolean },
): Promise<FscpProfileRecord> {
  try {
    await sealAndStoreProfile(vault, ownerNorm, source.record);
  } catch {
    // Keep plaintext LS for retry; still return the profile for this read.
    return source.record;
  }
  wipeLocalStorageProfile(ownerNorm);
  if (source.fromLegacyFlat) clearLegacyFlatKeys();
  return source.record;
}

export function createWebFscpKeyStorage(vault: FscpSealedVault = getDefaultFscpSealedVault()): FscpKeyStorageAdapter {
  return {
    async getProfile(ownerNorm) {
      try {
        const sealed = await loadUnsealedProfile(vault, ownerNorm);
        if (sealed) {
          wipeLocalStorageProfile(ownerNorm);
          return sealed;
        }
      } catch {
        // Vault unavailable — fall through to plaintext migrate/read (no new LS writes).
      }

      const source = readPlaintextMigrationSource(ownerNorm);
      if (!source) return null;

      try {
        return await migratePlaintextToVault(vault, ownerNorm, source);
      } catch {
        return source.record;
      }
    },

    async setProfile(ownerNorm, record) {
      await sealAndStoreProfile(vault, ownerNorm, record);
      wipeLocalStorageProfile(ownerNorm);
      // Only drop legacy flat keys if they belong to this owner (or have no owner tag).
      if (typeof localStorage !== "undefined") {
        const storedOwner = localStorage.getItem(FSCP_LS_OWNER);
        if (storedOwner == null || storedOwner.trim().toLowerCase() === ownerNorm) {
          clearLegacyFlatKeys();
        }
      }
    },

    async clearProfile(ownerNorm) {
      wipeLocalStorageProfile(ownerNorm);
      try {
        await vault.deleteSealed(ownerNorm);
      } catch {
        /* vault may be unavailable; LS already wiped */
      }
    },

    async clearAllProfiles() {
      wipeAllLocalStorageProfiles();
      try {
        await vault.clearAllSealed();
      } catch {
        /* best-effort */
      }
    },
  };
}

export const webFscpKeyStorage: FscpKeyStorageAdapter = createWebFscpKeyStorage();

/**
 * Serialized `FscpProfileRecord` of one owner, or `null` when this origin stores none.
 *
 * The wasm facade seals its own copy of the record (`WebFscpKeyStorage`, keyed by `profileId`) but
 * exports no record back, so the pinned read imports its session state from this JSON. The read goes
 * through the same vault/legacy migration as {@link webFscpKeyStorage.getProfile}: a profile that
 * still lives in plaintext `localStorage` is migrated exactly once.
 */
export async function readStoredProfileRecordJson(
  ownerNorm: string,
  storage: FscpKeyStorageAdapter = webFscpKeyStorage,
): Promise<string | null> {
  const record = await storage.getProfile(ownerNorm);
  return record === null ? null : JSON.stringify(record);
}
