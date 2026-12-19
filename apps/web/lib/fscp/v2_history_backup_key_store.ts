/**
 * Web sealed store for the derived FCS-2 history-backup key material.
 *
 * Mirrors the legacy FSCP vault pattern: one non-extractable AES-GCM wrap key lives in
 * IndexedDB and seals one JSON material record per owner (AAD binds the normalized owner).
 * Only the derived history key and its KDF block are stored, never the account password and
 * never message plaintext; an unavailable IndexedDB/WebCrypto degrades to "no cached key".
 */

import {
  parseHistoryBackupKeyMaterialV2,
  type V2HistoryBackupKeyMaterial,
  type V2HistoryBackupKeyStore,
} from "@flora/client-core/fscp";

const DB_NAME = "flora-fscp-v2-history-keys";
const DB_VERSION = 1;
const META_STORE = "meta";
const KEYS_STORE = "keys";
const WRAP_KEY_ID = "wrapKey";
const BLOB_VERSION = 1;

type SealedHistoryKeyBlob = Readonly<{
  v: number;
  iv: ArrayBuffer;
  ct: ArrayBuffer;
}>;

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

function subtleCrypto(): SubtleCrypto | null {
  try {
    return globalThis.crypto?.subtle ?? null;
  } catch {
    return null;
  }
}

function toArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

function asArrayBuffer(value: unknown): ArrayBuffer | null {
  if (value instanceof ArrayBuffer) return value;
  if (ArrayBuffer.isView(value)) {
    const view = value as ArrayBufferView;
    return view.buffer.slice(view.byteOffset, view.byteOffset + view.byteLength) as ArrayBuffer;
  }
  return null;
}

function aadForOwner(owner: string): ArrayBuffer {
  return toArrayBuffer(new TextEncoder().encode(owner));
}

function normalizeBlob(raw: unknown): SealedHistoryKeyBlob | null {
  if (typeof raw !== "object" || raw === null) return null;
  const record = raw as Record<string, unknown>;
  if (record.v !== BLOB_VERSION) return null;
  const iv = asArrayBuffer(record.iv);
  const ct = asArrayBuffer(record.ct);
  if (iv === null || ct === null) return null;
  return { v: BLOB_VERSION, iv, ct };
}

function openDb(): Promise<IDBDatabase> {
  if (typeof indexedDB === "undefined") {
    return Promise.reject(new Error("history key vault: IndexedDB unavailable."));
  }
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onerror = () =>
      reject(request.error ?? new Error("history key vault: IndexedDB open failed."));
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(META_STORE)) {
        db.createObjectStore(META_STORE);
      }
      if (!db.objectStoreNames.contains(KEYS_STORE)) {
        db.createObjectStore(KEYS_STORE);
      }
    };
    request.onsuccess = () => resolve(request.result);
  });
}

async function withDb<T>(fn: (db: IDBDatabase) => Promise<T>): Promise<T> {
  const db = await openDb();
  try {
    return await fn(db);
  } finally {
    db.close();
  }
}

function idbReq<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onerror = () =>
      reject(request.error ?? new Error("history key vault: IndexedDB request failed."));
    request.onsuccess = () => resolve(request.result);
  });
}

function idbTxDone(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () =>
      reject(tx.error ?? new Error("history key vault: IndexedDB transaction failed."));
    tx.onabort = () =>
      reject(tx.error ?? new Error("history key vault: IndexedDB transaction aborted."));
  });
}

async function readWrapKey(): Promise<CryptoKey | null> {
  return withDb(async (db) => {
    const tx = db.transaction(META_STORE, "readonly");
    const key = await idbReq(tx.objectStore(META_STORE).get(WRAP_KEY_ID));
    await idbTxDone(tx);
    return key instanceof CryptoKey ? key : null;
  });
}

async function ensureWrapKey(subtle: SubtleCrypto): Promise<CryptoKey> {
  const existing = await readWrapKey();
  if (existing !== null) return existing;
  const candidate = (await subtle.generateKey(
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  )) as CryptoKey;
  return withDb(async (db) => {
    const tx = db.transaction(META_STORE, "readwrite");
    const store = tx.objectStore(META_STORE);
    const current = await idbReq(store.get(WRAP_KEY_ID));
    if (current instanceof CryptoKey) {
      await idbTxDone(tx);
      return current;
    }
    store.put(candidate, WRAP_KEY_ID);
    await idbTxDone(tx);
    return candidate;
  });
}

async function deleteKey(owner: string): Promise<void> {
  try {
    await withDb(async (db) => {
      const tx = db.transaction(KEYS_STORE, "readwrite");
      tx.objectStore(KEYS_STORE).delete(owner);
      await idbTxDone(tx);
    });
  } catch {
    // Best-effort cleanup.
  }
}

async function load(ownerUserUuid: string): Promise<V2HistoryBackupKeyMaterial | null> {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return null;
  const subtle = subtleCrypto();
  if (subtle === null) return null;
  let blob: SealedHistoryKeyBlob | null;
  try {
    blob = await withDb(async (db) => {
      const tx = db.transaction(KEYS_STORE, "readonly");
      const raw = await idbReq(tx.objectStore(KEYS_STORE).get(owner));
      await idbTxDone(tx);
      return normalizeBlob(raw);
    });
  } catch {
    return null;
  }
  if (blob === null) return null;
  let wrapKey: CryptoKey | null;
  try {
    wrapKey = await readWrapKey();
  } catch {
    return null;
  }
  if (wrapKey === null) return null;
  try {
    const plainBuf = await subtle.decrypt(
      { name: "AES-GCM", iv: blob.iv, additionalData: aadForOwner(owner) },
      wrapKey,
      blob.ct,
    );
    const parsed = JSON.parse(new TextDecoder().decode(plainBuf)) as unknown;
    const material = parseHistoryBackupKeyMaterialV2(parsed);
    if (material === null) {
      await deleteKey(owner);
      return null;
    }
    return material;
  } catch {
    await deleteKey(owner);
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
  const subtle = subtleCrypto();
  if (subtle === null) return;
  try {
    const wrapKey = await ensureWrapKey(subtle);
    const iv = new Uint8Array(12);
    globalThis.crypto.getRandomValues(iv);
    const ct = await subtle.encrypt(
      {
        name: "AES-GCM",
        iv: toArrayBuffer(iv),
        additionalData: aadForOwner(owner),
      },
      wrapKey,
      toArrayBuffer(new TextEncoder().encode(JSON.stringify(parsed))),
    );
    const blob: SealedHistoryKeyBlob = { v: BLOB_VERSION, iv: toArrayBuffer(iv), ct };
    await withDb(async (db) => {
      const tx = db.transaction(KEYS_STORE, "readwrite");
      tx.objectStore(KEYS_STORE).put(blob, owner);
      await idbTxDone(tx);
    });
  } catch {
    // Best-effort: the in-memory key still works for this page.
  }
}

const keyStore: V2HistoryBackupKeyStore = {
  load,
  save,
  async clear(ownerUserUuid) {
    const owner = normalizeOwner(ownerUserUuid);
    if (owner) await deleteKey(owner);
  },
};

/** Process-wide key store bound to the web history backup session. */
export function getV2HistoryBackupKeyStore(): V2HistoryBackupKeyStore {
  return keyStore;
}

/** Drop every cached history key of this origin (logout / session cleared). */
export async function clearAllV2HistoryBackupKeys(): Promise<void> {
  try {
    await withDb(async (db) => {
      const tx = db.transaction([KEYS_STORE, META_STORE], "readwrite");
      tx.objectStore(KEYS_STORE).clear();
      tx.objectStore(META_STORE).clear();
      await idbTxDone(tx);
    });
  } catch {
    // Best-effort: an unavailable vault clears nothing and never breaks logout.
  }
}
