import type { FscpKeyStorageAdapter } from "@flora/client-core/fscp";
import { clearFacadeProfile, clearFacadeProfiles } from "./facade";
import { webFscpKeyStorage } from "./storage";

/** Legacy shared keys (pre per-user profiles). */
const LS_AG = "flora.fscp.agreementPrivateB64";
const LS_SG = "flora.fscp.signingPrivateB64";
const LS_DEV = "flora.fscp.deviceUuidFromServer";
const LS_OWNER = "flora.fscp.ownerUserUuid";

export type FscpLocalMaterial = {
  agreementPrivateKey: Uint8Array;
  signingPrivateKey: Uint8Array;
  deviceUuidFromServer: string | null;
};

/** Removes only the legacy shared keys (migration). */
export function clearFscpLegacyFlatKeys(): void {
  if (typeof localStorage === "undefined") return;
  localStorage.removeItem(LS_AG);
  localStorage.removeItem(LS_SG);
  localStorage.removeItem(LS_DEV);
  localStorage.removeItem(LS_OWNER);
}

/** Explicit wipe of one user's FSCP profile on this device (not called by a normal `clearSession`). */
export async function clearFscpMaterialForUser(
  ownerUserUuid: string,
  storage: FscpKeyStorageAdapter = webFscpKeyStorage,
): Promise<void> {
  const k = ownerUserUuid.trim().toLowerCase();
  if (!k) return;
  // The vault wipe must not depend on the facade: a stale wasm artifact has to leave the primary
  // copy deleted. The sealed facade copy is a derived document; its failure is reported after the
  // vault is gone, and the next successful restore or another account's login replaces it.
  let facadeError: unknown = null;
  try {
    await clearFacadeProfile(k);
  } catch (error) {
    facadeError = error;
  }
  await storage.clearProfile(k);
  if (facadeError !== null) throw facadeError;
}

/**
 * Full FSCP device-material reset in this origin (sealed vault + residual LS + legacy + facade).
 * A normal logout keeps the keys — see `clearSession` in `lib/auth.ts`.
 */
export async function clearFscpDeviceMaterial(
  storage: FscpKeyStorageAdapter = webFscpKeyStorage,
): Promise<void> {
  let facadeError: unknown = null;
  try {
    await clearFacadeProfiles();
  } catch (error) {
    facadeError = error;
  }
  clearFscpLegacyFlatKeys();
  await storage.clearAllProfiles();
  if (facadeError !== null) throw facadeError;
}

/** @deprecated Use {@link clearFscpDeviceMaterial}. */
export async function clearFscpLocalStorage(): Promise<void> {
  await clearFscpDeviceMaterial();
}
