/**
 * Mobile sealed store for the derived FCS-2 history-backup key material.
 *
 * SecureStore (Android Keystore / iOS Keychain backed) keeps one JSON material record per
 * normalized owner; a small MMKV index lists owners so logout can wipe every cached key.
 * Only the derived history key and its KDF block are stored, never the account password and
 * never message plaintext.
 */

import {
  parseHistoryBackupKeyMaterialV2,
  type V2HistoryBackupKeyMaterial,
  type V2HistoryBackupKeyStore,
} from "@flora/client-core/fscp";
import * as SecureStore from "expo-secure-store";
import { mmkv } from "@/lib/mmkv";

const KEY_PREFIX = "flora.fscp.v2.historyKey.";
const OWNERS_INDEX_KEY = "flora.fscp.v2.historyKey.owners";

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

function itemKey(owner: string): string {
  return `${KEY_PREFIX}${owner}`;
}

function readOwners(): string[] {
  try {
    const raw = mmkv.getString(OWNERS_INDEX_KEY);
    if (raw === null || raw === undefined || raw.length === 0) return [];
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (value): value is string => typeof value === "string" && value.length > 0,
    );
  } catch {
    return [];
  }
}

function writeOwners(owners: readonly string[]): void {
  try {
    if (owners.length === 0) {
      mmkv.delete(OWNERS_INDEX_KEY);
    } else {
      mmkv.set(OWNERS_INDEX_KEY, JSON.stringify([...new Set(owners)]));
    }
  } catch {
    // The index is only needed to wipe every key on logout.
  }
}

function rememberOwner(owner: string): void {
  const owners = readOwners();
  if (!owners.includes(owner)) writeOwners([...owners, owner]);
}

function forgetOwner(owner: string): void {
  const owners = readOwners();
  if (owners.includes(owner)) writeOwners(owners.filter((value) => value !== owner));
}

async function load(ownerUserUuid: string): Promise<V2HistoryBackupKeyMaterial | null> {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return null;
  try {
    const raw = await SecureStore.getItemAsync(itemKey(owner));
    if (raw === null || raw.length === 0) return null;
    const material = parseHistoryBackupKeyMaterialV2(JSON.parse(raw) as unknown);
    if (material === null) {
      await SecureStore.deleteItemAsync(itemKey(owner)).catch(() => undefined);
      forgetOwner(owner);
      return null;
    }
    return material;
  } catch {
    return null;
  }
}

async function save(
  ownerUserUuid: string,
  material: V2HistoryBackupKeyMaterial,
): Promise<void> {
  const owner = normalizeOwner(ownerUserUuid);
  const parsed = parseHistoryBackupKeyMaterialV2(material);
  if (!owner || parsed === null) return;
  try {
    await SecureStore.setItemAsync(itemKey(owner), JSON.stringify(parsed));
    rememberOwner(owner);
  } catch {
    // Best-effort: the in-memory key still works for this process.
  }
}

async function clear(ownerUserUuid: string): Promise<void> {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  try {
    await SecureStore.deleteItemAsync(itemKey(owner));
  } catch {
    // Best-effort cleanup.
  }
  forgetOwner(owner);
}

const keyStore: V2HistoryBackupKeyStore = { load, save, clear };

/** Key store bound to the mobile history backup session. */
export function getV2HistoryBackupKeyStore(): V2HistoryBackupKeyStore {
  return keyStore;
}

/** Drop every cached history key of this installation (logout / session cleared). */
export async function clearAllV2HistoryBackupKeys(): Promise<void> {
  const owners = readOwners();
  for (const owner of owners) {
    try {
      await SecureStore.deleteItemAsync(itemKey(owner));
    } catch {
      // Best-effort cleanup: continue with the remaining owners.
    }
  }
  writeOwners([]);
}
