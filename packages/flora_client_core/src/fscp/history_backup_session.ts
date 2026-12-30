/**
 * Process-local history backup session: decrypted-entry cache, capture queue and sync.
 *
 * A device caches decrypted message plaintexts keyed by the exact wire hash, batches new
 * entries and uploads them into the account's encrypted history backup on the server (merged,
 * password-sealed). The cache also answers fallback lookups when a local decrypt cannot open
 * an old message (for example an own message sent from another device, or a legacy `fscp1:`
 * row a v2-only device has no v1 material for).
 *
 * The account password comes only from the injected in-memory provider and is never stored.
 * A device that proved the password may cache the derived history key material in the injected
 * sealed key store, so capturing, uploading and reading history keep working after the short
 * password handoff expires or the app reloads. Every network, storage or crypto failure is
 * swallowed: history sync is best-effort and never affects message rendering, sending or
 * provisioning.
 */

import {
  buildHistoryBackupEntryV2,
  FSCP_V2_MAX_HISTORY_ENTRIES,
  historyWireHashV2,
  normalizeFscpMessagePlaintext,
  type FscpMessagePlaintext,
  type HistoryBackupEntryV2,
  type HistoryBackupRecordV2,
} from "@flora/fscp";
import {
  createHistoryBackupKeyMaterialV2,
  fetchHistoryBackupRecordV2,
  mergeHistoryBackupEntriesWithKeyV2,
  openHistoryBackupRecordWithKeyV2,
  parseHistoryBackupKeyMaterialV2,
  V2HistoryBackupKeyMismatchError,
  type V2HistoryBackupFetch,
  type V2HistoryBackupKeyMaterial,
} from "./history_backup_api.js";

export type V2HistoryLookupFetch = V2HistoryBackupFetch;

/** Sealed per-owner storage for derived history key material (never the password). */
export type V2HistoryBackupKeyStore = Readonly<{
  load: (ownerUserUuid: string) => Promise<V2HistoryBackupKeyMaterial | null>;
  save: (ownerUserUuid: string, material: V2HistoryBackupKeyMaterial) => Promise<void>;
  clear?: (ownerUserUuid: string) => Promise<void>;
}>;

export type V2HistoryBackupSessionDeps = Readonly<{
  /** In-memory account password for the owner, or null when unavailable. */
  getPassword: (ownerUserUuid: string) => string | null;
  /** This device's canonical v2 UUID. */
  getDeviceUuid: (ownerUserUuid: string) => string;
  /**
   /** Device-local sealed key storage. A cached key lets this device upload and read history
   * without the password; an empty or failing store behaves as "no cached key".
   */
  keyStore?: V2HistoryBackupKeyStore;
  /** Lazy crypto loader (web libsodium) awaited before any key derivation or sealing. */
  prepare?: () => Promise<void>;
  /** Resolves the current primary epoch when a capture uploads after a reload. */
  getPrimaryKeyEpochId?: (ownerUserUuid: string) => Promise<string | null>;
  fetchImpl?: V2HistoryLookupFetch;
  now?: () => string;
  /** Clock for lookup-sync throttling; defaults to `Date.now`. */
  nowMs?: () => number;
  /** Debounce window for queued capture entries; defaults to 1500 ms. */
  flushDelayMs?: number;
  /**
   * Upper bound of the per-owner memory cache and pending upload queue; defaults to
   * `FSCP_V2_MAX_HISTORY_ENTRIES` and is clamped to `[1, FSCP_V2_MAX_HISTORY_ENTRIES]`.
   */
  maxEntries?: number;
  /** Optional timer seam (node tests can use it to avoid real timers). */
  schedule?: (callback: () => void, delayMs: number) => void;
}>;

export type V2HistoryBackupSession = Readonly<{
  rememberContext: (ownerUserUuid: string, primaryKeyEpochId: string) => void;
  /** Persist key material derived from a proven password (login, sync or password rotation). */
  rememberKey: (
    ownerUserUuid: string,
    keyMaterial: V2HistoryBackupKeyMaterial,
  ) => Promise<void>;
  sync: (ownerUserUuid: string, primaryKeyEpochId?: string) => Promise<void>;
  capture: (ownerUserUuid: string, wire: string, plaintext: unknown) => void;
  lookup: (ownerUserUuid: string, wire: string) => FscpMessagePlaintext | null;
  /** Lookup in memory, then run one throttled server sync and retry the lookup. */
  lookupOrSync: (ownerUserUuid: string, wire: string) => Promise<FscpMessagePlaintext | null>;
  flush: (ownerUserUuid: string) => Promise<void>;
}>;

type OwnerState = {
  contextEpochId: string | null;
  entries: Map<string, HistoryBackupEntryV2>;
  pending: HistoryBackupEntryV2[];
  flushTimer: boolean;
  inFlight: Promise<void> | null;
  syncInFlight: Promise<void> | null;
  lastLookupSyncAtMs: number | null;
  keyMaterial: V2HistoryBackupKeyMaterial | null;
  keyLoaded: boolean;
  keyLoadPromise: Promise<V2HistoryBackupKeyMaterial | null> | null;
};

/** Minimum gap between lookup-triggered server syncs for one owner. */
const LOOKUP_SYNC_THROTTLE_MS = 5_000;

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

function clampMaxEntries(requested: number | undefined): number {
  if (requested === undefined) return FSCP_V2_MAX_HISTORY_ENTRIES;
  if (!Number.isInteger(requested) || requested < 1) return 1;
  return Math.min(requested, FSCP_V2_MAX_HISTORY_ENTRIES);
}

export function createV2HistoryBackupSession(
  deps: V2HistoryBackupSessionDeps,
): V2HistoryBackupSession {
  const states = new Map<string, OwnerState>();
  const now = deps.now ?? (() => new Date().toISOString());
  const nowMs = deps.nowMs ?? (() => Date.now());
  const delay = deps.flushDelayMs ?? 1500;
  const maxEntries = clampMaxEntries(deps.maxEntries);
  const schedule =
    deps.schedule ?? ((callback: () => void, ms: number) => void setTimeout(callback, ms));

  function stateOf(owner: string): OwnerState {
    let state = states.get(owner);
    if (state === undefined) {
      state = {
        contextEpochId: null,
        entries: new Map(),
        pending: [],
        flushTimer: false,
        inFlight: null,
        syncInFlight: null,
        lastLookupSyncAtMs: null,
        keyMaterial: null,
        keyLoaded: false,
        keyLoadPromise: null,
      };
      states.set(owner, state);
    }
    return state;
  }

  function rememberEntry(state: OwnerState, entry: HistoryBackupEntryV2): void {
    if (state.entries.has(entry.wireHashBase64Url)) return;
    state.entries.set(entry.wireHashBase64Url, entry);
    while (state.entries.size > maxEntries) {
      const oldest = state.entries.keys().next();
      if (oldest.done) break;
      state.entries.delete(oldest.value);
    }
  }

  function trimPending(state: OwnerState): void {
    if (state.pending.length > maxEntries) {
      state.pending = state.pending.slice(state.pending.length - maxEntries);
    }
  }

  function enqueuePending(state: OwnerState, entry: HistoryBackupEntryV2): void {
    state.pending.push(entry);
    trimPending(state);
  }

  function requestOptions(deviceUuid: string): {
    deviceUuid: string;
    fetchImpl?: V2HistoryLookupFetch;
  } {
    return {
      deviceUuid,
      ...(deps.fetchImpl ? { fetchImpl: deps.fetchImpl } : {}),
    };
  }

  async function loadStoredKey(
    owner: string,
    state: OwnerState,
  ): Promise<V2HistoryBackupKeyMaterial | null> {
    if (state.keyMaterial !== null) return state.keyMaterial;
    if (state.keyLoadPromise !== null) return state.keyLoadPromise;
    if (state.keyLoaded || deps.keyStore === undefined) return null;
    const loading = (async () => {
      try {
        const parsed = parseHistoryBackupKeyMaterialV2(await deps.keyStore?.load(owner));
        if (parsed !== null) state.keyMaterial = parsed;
        return parsed;
      } catch {
        return null;
      } finally {
        state.keyLoaded = true;
        state.keyLoadPromise = null;
      }
    })();
    state.keyLoadPromise = loading;
    return loading;
  }

  async function persistKey(
    owner: string,
    state: OwnerState,
    keyMaterial: V2HistoryBackupKeyMaterial,
  ): Promise<void> {
    const parsed = parseHistoryBackupKeyMaterialV2(keyMaterial);
    if (parsed === null) return;
    state.keyMaterial = parsed;
    state.keyLoaded = true;
    if (deps.keyStore !== undefined) {
      try {
        await deps.keyStore.save(owner, parsed);
      } catch {
        // An unavailable vault keeps the in-memory key usable for this process.
      }
    }
  }

  function canFlush(owner: string, state: OwnerState): boolean {
    if (deps.getDeviceUuid(owner).trim().length === 0) return false;
    const hasEpoch =
      (state.contextEpochId?.trim() ?? "").length > 0 ||
      deps.getPrimaryKeyEpochId !== undefined;
    if (!hasEpoch) return false;
    return (
      state.keyMaterial !== null ||
      deps.getPassword(owner) !== null ||
      deps.keyStore !== undefined
    );
  }

  async function resolveEpoch(owner: string, state: OwnerState): Promise<string> {
    const remembered = state.contextEpochId?.trim() ?? "";
    if (remembered.length > 0) return remembered;
    if (deps.getPrimaryKeyEpochId === undefined) return "";
    try {
      const resolved = (await deps.getPrimaryKeyEpochId(owner))?.trim() ?? "";
      if (resolved.length > 0) state.contextEpochId = resolved;
      return resolved;
    } catch {
      return "";
    }
  }

  function scheduleFlush(owner: string): void {
    const state = stateOf(owner);
    if (state.flushTimer) return;
    state.flushTimer = true;
    schedule(() => {
      state.flushTimer = false;
      void flushInternal(owner);
    }, delay);
  }

  async function prepareCrypto(): Promise<boolean> {
    if (deps.prepare === undefined) return true;
    try {
      await deps.prepare();
      return true;
    } catch {
      return false;
    }
  }

  async function syncInternal(owner: string, primaryKeyEpochId?: string): Promise<void> {
    const epoch = primaryKeyEpochId?.trim() ?? "";
    const state = stateOf(owner);
    if (epoch.length > 0) state.contextEpochId = epoch;
    const deviceUuid = deps.getDeviceUuid(owner).trim();
    if (deviceUuid.length === 0) return;
    const password = deps.getPassword(owner);
    let keyMaterial = await loadStoredKey(owner, state);
    if (password === null && keyMaterial === null) return;
    if (!(await prepareCrypto())) return;
    const record = await fetchHistoryBackupRecordV2(requestOptions(deviceUuid));
    if (record === null) {
      if (keyMaterial === null && password !== null) {
        try {
          keyMaterial = await createHistoryBackupKeyMaterialV2({ password, ownerUserUuid: owner });
        } catch {
          return;
        }
        await persistKey(owner, state, keyMaterial);
      }
    } else {
      let opened: Awaited<ReturnType<typeof openHistoryBackupRecordWithKeyV2>> | null = null;
      if (keyMaterial !== null) {
        try {
          opened = await openHistoryBackupRecordWithKeyV2({
            ownerUserUuid: owner,
            record,
            keyMaterial,
          });
        } catch {
          opened = null;
        }
      }
      if (opened === null && password !== null) {
        try {
          const derived = await createHistoryBackupKeyMaterialV2({
            password,
            kdf: record.kdf,
          });
          opened = await openHistoryBackupRecordWithKeyV2({
            ownerUserUuid: owner,
            record,
            keyMaterial: derived,
          });
          keyMaterial = derived;
        } catch {
          return;
        }
        await persistKey(owner, state, keyMaterial);
      }
      if (opened === null) return;
      if ((state.contextEpochId?.trim() ?? "").length === 0) {
        state.contextEpochId = record.primaryKeyEpochId;
      }
      for (const entry of opened.plaintext.entries) {
        rememberEntry(state, entry);
      }
    }
    if (state.pending.length > 0) {
      await flushInternal(owner);
    }
  }

  async function flushInternal(owner: string): Promise<void> {
    const state = stateOf(owner);
    if (state.inFlight !== null) return state.inFlight;
    if (state.pending.length === 0) return;
    const running = (async () => {
      try {
        if (!(await prepareCrypto())) return;
        while (state.pending.length > 0) {
          const deviceUuid = deps.getDeviceUuid(owner).trim();
          if (deviceUuid.length === 0) return;
          const epoch = await resolveEpoch(owner, state);
          if (epoch.length === 0) return;
          let keyMaterial = await loadStoredKey(owner, state);
          const password = deps.getPassword(owner);
          if (keyMaterial === null && password === null) return;
          const batch = state.pending;
          state.pending = [];
          let uploaded = false;
          try {
            for (let attempt = 0; attempt < 2; attempt += 1) {
              if (keyMaterial === null) {
                if (password === null) break;
                try {
                  keyMaterial = await createHistoryBackupKeyMaterialV2({
                    password,
                    ownerUserUuid: owner,
                  });
                } catch {
                  break;
                }
                await persistKey(owner, state, keyMaterial);
              }
              const material = keyMaterial;
              if (material === null) break;
              try {
                await mergeHistoryBackupEntriesWithKeyV2({
                  ownerUserUuid: owner,
                  keyMaterial: material,
                  deviceUuid,
                  primaryKeyEpochId: epoch,
                  entries: batch,
                  ...(deps.fetchImpl ? { fetchImpl: deps.fetchImpl } : {}),
                  now,
                });
                uploaded = true;
                break;
              } catch (error) {
                if (
                  attempt === 0 &&
                  password !== null &&
                  error instanceof V2HistoryBackupKeyMismatchError
                ) {
                  let existing: HistoryBackupRecordV2 | null = null;
                  try {
                    existing = await fetchHistoryBackupRecordV2(
                      requestOptions(deviceUuid),
                    );
                  } catch {
                    break;
                  }
                  try {
                    keyMaterial = await createHistoryBackupKeyMaterialV2({
                      password,
                      ...(existing !== null ? { kdf: existing.kdf } : {}),
                    });
                  } catch {
                    break;
                  }
                  await persistKey(owner, state, keyMaterial);
                  continue;
                }
                break;
              }
            }
          } finally {
            if (!uploaded) {
              state.pending = [...batch, ...state.pending];
              trimPending(state);
            }
          }
          if (!uploaded) return;
        }
      } finally {
        state.inFlight = null;
      }
    })();
    state.inFlight = running;
    return running;
  }

  function lookup(ownerUserUuid: string, wire: string): FscpMessagePlaintext | null {
    const owner = normalizeOwner(ownerUserUuid);
    if (!owner) return null;
    try {
      const state = states.get(owner);
      if (state === undefined) return null;
      const entry = state.entries.get(historyWireHashV2(wire));
      if (entry === undefined) return null;
      return normalizeFscpMessagePlaintext(entry.plaintext);
    } catch {
      return null;
    }
  }

  return {
    rememberContext(ownerUserUuid, primaryKeyEpochId) {
      const owner = normalizeOwner(ownerUserUuid);
      const epoch = primaryKeyEpochId.trim();
      if (!owner || !epoch) return;
      const state = stateOf(owner);
      state.contextEpochId = epoch;
      if (state.pending.length > 0 && canFlush(owner, state)) {
        scheduleFlush(owner);
      }
    },

    async rememberKey(ownerUserUuid, keyMaterial) {
      const owner = normalizeOwner(ownerUserUuid);
      if (!owner) return;
      try {
        const state = stateOf(owner);
        await persistKey(owner, state, keyMaterial);
        if (state.pending.length > 0 && canFlush(owner, state)) {
          scheduleFlush(owner);
        }
      } catch {
        // Persisting derived material is best-effort.
      }
    },

    async sync(ownerUserUuid, primaryKeyEpochId) {
      const owner = normalizeOwner(ownerUserUuid);
      if (!owner) return;
      try {
        await syncInternal(owner, primaryKeyEpochId);
      } catch {
        // History sync is best-effort.
      }
    },

    capture(ownerUserUuid, wire, plaintext) {
      const owner = normalizeOwner(ownerUserUuid);
      if (!owner) return;
      try {
        const entry = buildHistoryBackupEntryV2({ wire, plaintext });
        const state = stateOf(owner);
        if (state.entries.has(entry.wireHashBase64Url)) return;
        rememberEntry(state, entry);
        enqueuePending(state, entry);
        if (canFlush(owner, state)) {
          scheduleFlush(owner);
        }
      } catch {
        // A malformed plaintext never breaks the receive path.
      }
    },

    lookup,

    async lookupOrSync(ownerUserUuid, wire) {
      const owner = normalizeOwner(ownerUserUuid);
      if (!owner) return null;
      const direct = lookup(owner, wire);
      if (direct !== null) return direct;
      const state = stateOf(owner);
      const password = deps.getPassword(owner);
      const keyMaterial = await loadStoredKey(owner, state);
      if (password === null && keyMaterial === null) return null;
      let pending = state.syncInFlight;
      if (pending === null) {
        const currentMs = nowMs();
        if (
          state.lastLookupSyncAtMs !== null &&
          currentMs - state.lastLookupSyncAtMs < LOOKUP_SYNC_THROTTLE_MS
        ) {
          return null;
        }
        state.lastLookupSyncAtMs = currentMs;
        const run = syncInternal(owner).catch(() => undefined);
        const tracked = run.finally(() => {
          if (state.syncInFlight === tracked) state.syncInFlight = null;
        });
        state.syncInFlight = tracked;
        pending = tracked;
      }
      await pending;
      return lookup(owner, wire);
    },

    async flush(ownerUserUuid) {
      const owner = normalizeOwner(ownerUserUuid);
      if (!owner) return;
      try {
        await flushInternal(owner);
      } catch {
        // Best-effort by contract.
      }
    },
  };
}
