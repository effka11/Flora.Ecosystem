/**
 * Client API for the encrypted chat history backup v2 (`fscp_v2.md` §10.5).
 *
 * The server stores one opaque record per account and gates it by history protection: an
 * untrusted device receives 403 until a trusted device approves it. Sealing and opening happen
 * entirely on the client with the account password or the derived key material cached in the
 * device's sealed storage; this module never stores the password, never logs plaintext and
 * never sends key material outside the record ciphertext.
 */

import {
  buildHistoryBackupEntryV2,
  defaultHistoryBackupKdfV2,
  deriveHistoryBackupKeyV2,
  FSCP_V2_HISTORY_KDF_MAX_ITERATIONS,
  FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB,
  FSCP_V2_HISTORY_KDF_MIN_ITERATIONS,
  FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
  FSCP_V2_HISTORY_KDF_PARALLELISM,
  FSCP_V2_HISTORY_KEY_BYTES,
  FSCP_V2_HISTORY_SALT_BYTES,
  FSCP_V2_MAX_HISTORY_BACKUP_BYTES,
  fromBase64Url,
  mergeHistoryBackupPlaintextV2,
  openHistoryBackupRecordV2,
  parseHistoryBackupRecordV2,
  sealHistoryBackupRecordV2,
  toBase64Url,
  type HistoryBackupEntryV2,
  type HistoryBackupKdfParamsV2,
  type HistoryBackupPlaintextV2,
  type HistoryBackupRecordV2,
} from "@flora/fscp";
import { authFetch } from "../api/client.js";
import {
  MAX_API_ERROR_CODE_CHARS,
  readBoundedErrorBody,
  readBoundedResponseBody,
} from "../api/errors.js";

export const V2_HISTORY_BACKUP_PATH = "/api/messaging/e2e/history-backup";

/**
 * Upper bound on a history-backup response body: the outer record is capped at 8 MiB canonical
 * JSON (`FSCP_V2_MAX_HISTORY_BACKUP_BYTES`), plus 64 KiB for the `{historyBackup}` wrapper and
 * whitespace. A larger body is malformed and rejected before parsing.
 */
const V2_HISTORY_BACKUP_MAX_RESPONSE_BYTES = FSCP_V2_MAX_HISTORY_BACKUP_BYTES + 64 * 1024;

export type V2HistoryBackupFetch = (path: string, init?: RequestInit) => Promise<Response>;

export type V2HistoryBackupRequestOptions = Readonly<{
  deviceUuid: string;
  fetchImpl?: V2HistoryBackupFetch;
}>;

/**
 * Derived history-backup key material cached on a device that proved the account password.
 *
 * The key is `Argon2id(password, kdf)` and the KDF block is kept beside it so the record can be
 * re-sealed with the same salt: another device still derives the same key from the password.
 * It never contains the password and is persisted only in the device's sealed storage.
 */
export type V2HistoryBackupKeyMaterial = Readonly<{
  keyBase64Url: string;
  kdf: HistoryBackupKdfParamsV2;
}>;

/** The cached key material does not match the KDF block of the stored record. */
export class V2HistoryBackupKeyMismatchError extends Error {
  constructor(message = "history backup key does not match the stored record.") {
    super(message);
    this.name = "V2HistoryBackupKeyMismatchError";
  }
}

/** HTTP failure of the history backup API with its stable status and optional server code. */
export class V2HistoryBackupHttpError extends Error {
  readonly status: number;
  readonly code: string | null;

  constructor(message: string, status: number, code: string | null) {
    super(message);
    this.name = "V2HistoryBackupHttpError";
    this.status = status;
    this.code = code;
  }
}

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

function historyPath(deviceUuid: string): string {
  const device = deviceUuid.trim();
  if (!device) throw new Error("deviceUuid is required for the history backup API.");
  return `${V2_HISTORY_BACKUP_PATH}?deviceUuid=${encodeURIComponent(device)}`;
}

function fetchImplOf(options: V2HistoryBackupRequestOptions): V2HistoryBackupFetch {
  return options.fetchImpl ?? authFetch;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function randomBytes(length: number): Uint8Array {
  const bytes = new Uint8Array(length);
  globalThis.crypto.getRandomValues(bytes);
  return bytes;
}

function uuidV4(): string {
  const bytes = randomBytes(16);
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function defaultKdf(): HistoryBackupKdfParamsV2 {
  return {
    name: "argon2id",
    memoryKiB: FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
    iterations: FSCP_V2_HISTORY_KDF_MIN_ITERATIONS,
    parallelism: FSCP_V2_HISTORY_KDF_PARALLELISM,
    saltBase64Url: toBase64Url(randomBytes(FSCP_V2_HISTORY_SALT_BYTES)),
  };
}

const HISTORY_BASE64URL_RE = /^[A-Za-z0-9_-]+$/;
const HISTORY_KDF_KEYS = [
  "name",
  "memoryKiB",
  "iterations",
  "parallelism",
  "saltBase64Url",
] as const;

function decodeStrictHistoryBase64Url(value: unknown, expectedBytes: number): Uint8Array | null {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    !HISTORY_BASE64URL_RE.test(value) ||
    value.length % 4 === 1
  ) {
    return null;
  }
  try {
    const bytes = fromBase64Url(value);
    if (bytes.byteLength !== expectedBytes || toBase64Url(bytes) !== value) return null;
    return bytes;
  } catch {
    return null;
  }
}

function validateHistoryBackupKdfV2(raw: unknown): HistoryBackupKdfParamsV2 | null {
  if (!isRecord(raw)) return null;
  const keys = Object.keys(raw);
  if (
    keys.length !== HISTORY_KDF_KEYS.length ||
    keys.some((key) => !(HISTORY_KDF_KEYS as readonly string[]).includes(key))
  ) {
    return null;
  }
  const { name, memoryKiB, iterations, parallelism, saltBase64Url } = raw;
  if (name !== "argon2id") return null;
  if (
    !Number.isInteger(memoryKiB) ||
    (memoryKiB as number) < FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB ||
    (memoryKiB as number) > FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB
  ) {
    return null;
  }
  if (
    !Number.isInteger(iterations) ||
    (iterations as number) < FSCP_V2_HISTORY_KDF_MIN_ITERATIONS ||
    (iterations as number) > FSCP_V2_HISTORY_KDF_MAX_ITERATIONS
  ) {
    return null;
  }
  if (!Number.isInteger(parallelism) || parallelism !== FSCP_V2_HISTORY_KDF_PARALLELISM) {
    return null;
  }
  if (decodeStrictHistoryBase64Url(saltBase64Url, FSCP_V2_HISTORY_SALT_BYTES) === null) {
    return null;
  }
  return {
    name: "argon2id",
    memoryKiB: memoryKiB as number,
    iterations: iterations as number,
    parallelism: parallelism as number,
    saltBase64Url: saltBase64Url as string,
  };
}

function isSameHistoryBackupKdfV2(
  left: HistoryBackupKdfParamsV2,
  right: HistoryBackupKdfParamsV2,
): boolean {
  return (
    left.name === right.name &&
    left.memoryKiB === right.memoryKiB &&
    left.iterations === right.iterations &&
    left.parallelism === right.parallelism &&
    left.saltBase64Url === right.saltBase64Url
  );
}

/** Validate persisted or rotated key material; `null` for anything outside the closed shape. */
export function parseHistoryBackupKeyMaterialV2(raw: unknown): V2HistoryBackupKeyMaterial | null {
  if (!isRecord(raw)) return null;
  const keys = Object.keys(raw);
  if (
    keys.length !== 2 ||
    !keys.includes("keyBase64Url") ||
    !keys.includes("kdf")
  ) {
    return null;
  }
  if (decodeStrictHistoryBase64Url(raw.keyBase64Url, FSCP_V2_HISTORY_KEY_BYTES) === null) {
    return null;
  }
  const kdf = validateHistoryBackupKdfV2(raw.kdf);
  if (kdf === null) return null;
  return { keyBase64Url: raw.keyBase64Url as string, kdf };
}

function keyBytesOfHistoryMaterial(material: V2HistoryBackupKeyMaterial): Uint8Array {
  const key = decodeStrictHistoryBase64Url(material.keyBase64Url, FSCP_V2_HISTORY_KEY_BYTES);
  if (key === null) throw new Error("history-backup: malformed key material.");
  return key;
}

/**
 * Derive serializable key material from the account password.
 *
 * With `kdf` the key follows the stored record's parameters so it opens that record and
 * re-seals it under the same salt. Without `kdf` the deterministic default KDF of the owner is
 * used when `ownerUserUuid` is given, so every device of the account derives the same key for
 * a not-yet-created record; a random salt remains the fallback for callers without an owner.
 * The password itself is not retained.
 */
export async function createHistoryBackupKeyMaterialV2(params: {
  password: string;
  kdf?: HistoryBackupKdfParamsV2;
  ownerUserUuid?: string;
}): Promise<V2HistoryBackupKeyMaterial> {
  const owner = params.ownerUserUuid === undefined ? "" : normalizeOwner(params.ownerUserUuid);
  let kdf: HistoryBackupKdfParamsV2 | null;
  if (params.kdf !== undefined) {
    kdf = validateHistoryBackupKdfV2(params.kdf);
  } else if (owner.length > 0) {
    kdf = defaultHistoryBackupKdfV2(owner);
  } else {
    kdf = defaultKdf();
  }
  if (kdf === null) throw new Error("history-backup: malformed KDF parameters.");
  const key = await deriveHistoryBackupKeyV2({ password: params.password, kdf });
  return { keyBase64Url: toBase64Url(key), kdf };
}

async function errorStatus(response: Response, scope: string): Promise<V2HistoryBackupHttpError> {
  let code: string | null = null;
  try {
    const text = await readBoundedErrorBody(response);
    if (text.length > 0) {
      const body = JSON.parse(text) as unknown;
      if (isRecord(body) && typeof body.code === "string") {
        const candidate = body.code.trim();
        if (candidate.length > 0 && candidate.length <= MAX_API_ERROR_CODE_CHARS) code = candidate;
      }
    }
  } catch {
    // The status is the stable part of the failure.
  }
  return new V2HistoryBackupHttpError(
    code
      ? `${scope} failed: ${response.status} ${code}`
      : `${scope} failed: ${response.status}`,
    response.status,
    code,
  );
}

/** Read one success JSON body up to the protocol bound; a cut body is never parsed. */
async function readHistoryBackupJson(response: Response): Promise<unknown> {
  const { text, truncated } = await readBoundedResponseBody(
    response,
    V2_HISTORY_BACKUP_MAX_RESPONSE_BYTES,
  );
  if (truncated) throw new Error("history-backup: response body exceeds the size limit.");
  return JSON.parse(text) as unknown;
}

function isConflict(error: unknown): boolean {
  return error instanceof V2HistoryBackupHttpError && error.status === 409;
}

const HISTORY_BACKUP_MAX_CONFLICT_RETRIES = 3;

/** `GET .../history-backup`: the parsed outer record, or `null` on 404. */
export async function fetchHistoryBackupRecordV2(
  options: V2HistoryBackupRequestOptions,
): Promise<HistoryBackupRecordV2 | null> {
  const response = await fetchImplOf(options)(historyPath(options.deviceUuid), { method: "GET" });
  if (response.status === 404) return null;
  if (!response.ok) throw await errorStatus(response, "history-backup");
  const body = await readHistoryBackupJson(response);
  if (!isRecord(body)) throw new Error("history-backup: malformed response.");
  return parseHistoryBackupRecordV2(body.historyBackup);
}

/** `POST .../history-backup`: upload one sealed outer record. */
export async function uploadHistoryBackupRecordV2(
  record: HistoryBackupRecordV2,
  options: V2HistoryBackupRequestOptions,
): Promise<void> {
  const response = await fetchImplOf(options)(historyPath(options.deviceUuid), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(record),
  });
  if (!response.ok) throw await errorStatus(response, "history-backup");
}

export type V2LoadedHistoryBackup = Readonly<{
  record: HistoryBackupRecordV2;
  plaintext: HistoryBackupPlaintextV2;
}>;

/**
 * Open one fetched record with cached key material, without the account password.
 *
 * The record's KDF block must be the one the key was derived with; a record re-sealed under
 * another password throws {@link V2HistoryBackupKeyMismatchError} so the caller can re-derive.
 */
export async function openHistoryBackupRecordWithKeyV2(params: {
  ownerUserUuid: string;
  record: HistoryBackupRecordV2;
  keyMaterial: V2HistoryBackupKeyMaterial;
}): Promise<V2LoadedHistoryBackup> {
  const owner = normalizeOwner(params.ownerUserUuid);
  if (!owner) throw new Error("ownerUserUuid is required for the history backup API.");
  const material = parseHistoryBackupKeyMaterialV2(params.keyMaterial);
  if (material === null) throw new Error("history-backup: malformed key material.");
  if (!isSameHistoryBackupKdfV2(params.record.kdf, material.kdf)) {
    throw new V2HistoryBackupKeyMismatchError();
  }
  return openHistoryBackupRecordV2({
    record: params.record,
    key: keyBytesOfHistoryMaterial(material),
    expectedUserUuid: owner,
  });
}

/** Download and open the account history; `null` when the server has no record yet. */
export async function loadHistoryBackupPlaintextV2(
  params: V2HistoryBackupRequestOptions &
    Readonly<{
      ownerUserUuid: string;
      password: string;
    }>,
): Promise<V2LoadedHistoryBackup | null> {
  const record = await fetchHistoryBackupRecordV2(params);
  if (record === null) return null;
  const keyMaterial = await createHistoryBackupKeyMaterialV2({
    password: params.password,
    kdf: record.kdf,
  });
  return openHistoryBackupRecordWithKeyV2({
    ownerUserUuid: params.ownerUserUuid,
    record,
    keyMaterial,
  });
}

/** Download and open the account history with cached key material (no password needed). */
export async function loadHistoryBackupPlaintextWithKeyV2(
  params: V2HistoryBackupRequestOptions &
    Readonly<{
      ownerUserUuid: string;
      keyMaterial: V2HistoryBackupKeyMaterial;
    }>,
): Promise<V2LoadedHistoryBackup | null> {
  const record = await fetchHistoryBackupRecordV2(params);
  if (record === null) return null;
  return openHistoryBackupRecordWithKeyV2({
    ownerUserUuid: params.ownerUserUuid,
    record,
    keyMaterial: params.keyMaterial,
  });
}

export type V2MergeHistoryBackupParams = V2HistoryBackupRequestOptions &
  Readonly<{
    ownerUserUuid: string;
    password: string;
    primaryKeyEpochId: string;
    entries: readonly HistoryBackupEntryV2[];
    historyBackupKeyId?: string;
    newUuid?: () => string;
    now?: () => string;
  }>;

type V2MergeHistoryBackupEntriesParams = V2HistoryBackupRequestOptions &
  Readonly<{
    ownerUserUuid: string;
    primaryKeyEpochId: string;
    entries: readonly HistoryBackupEntryV2[];
    historyBackupKeyId?: string;
    newUuid?: () => string;
    now?: () => string;
  }>;

async function mergeHistoryBackupEntriesWithRecord(
  params: V2MergeHistoryBackupEntriesParams,
  keyMaterial: V2HistoryBackupKeyMaterial,
  existingRecord: HistoryBackupRecordV2 | null,
): Promise<HistoryBackupRecordV2> {
  const owner = normalizeOwner(params.ownerUserUuid);
  let existingEntries: readonly HistoryBackupEntryV2[] = [];
  let historyRevision = 1;
  let historyBackupKeyId = params.historyBackupKeyId ?? (params.newUuid ?? uuidV4)();
  const clock = params.now ?? (() => new Date().toISOString());
  let createdAt = clock();
  let kdf = keyMaterial.kdf;
  if (existingRecord !== null) {
    const opened = await openHistoryBackupRecordWithKeyV2({
      ownerUserUuid: owner,
      record: existingRecord,
      keyMaterial,
    });
    existingEntries = opened.plaintext.entries;
    historyRevision = existingRecord.historyRevision + 1;
    historyBackupKeyId = existingRecord.historyBackupKeyId;
    createdAt = existingRecord.createdAt;
    kdf = existingRecord.kdf;
  }
  const updatedAt = clock();
  const primaryKeyEpochId = params.primaryKeyEpochId.trim();
  const plaintext = mergeHistoryBackupPlaintextV2({
    userUuid: owner,
    primaryKeyEpochId,
    existing: existingEntries,
    incoming: params.entries,
  });
  const record = await sealHistoryBackupRecordV2({
    plaintext,
    key: keyBytesOfHistoryMaterial(keyMaterial),
    historyRevision,
    historyBackupKeyId,
    createdAt,
    updatedAt,
    kdf,
  });
  await uploadHistoryBackupRecordV2(record, params);
  return record;
}

/**
 * Merge entries into the stored history and upload the next revision.
 *
 * A concurrent upload from another device answers 409 `revision_conflict`; the merge re-reads
 * the latest record and retries so neither device drops entries. Existing entries win
 * duplicates; the primary epoch comes from the caller. A record that cannot be opened with this
 * password fails instead of being overwritten, so history is not silently lost.
 */
export async function mergeHistoryBackupEntriesV2(
  params: V2MergeHistoryBackupParams,
): Promise<HistoryBackupRecordV2> {
  const owner = normalizeOwner(params.ownerUserUuid);
  if (!owner) throw new Error("ownerUserUuid is required for the history backup API.");
  let lastError: unknown = null;
  for (let attempt = 0; attempt < HISTORY_BACKUP_MAX_CONFLICT_RETRIES; attempt += 1) {
    try {
      const existingRecord = await fetchHistoryBackupRecordV2(params);
      const keyMaterial = await createHistoryBackupKeyMaterialV2({
        password: params.password,
        ownerUserUuid: owner,
        ...(existingRecord !== null ? { kdf: existingRecord.kdf } : {}),
      });
      return await mergeHistoryBackupEntriesWithRecord(
        { ...params, ownerUserUuid: owner },
        keyMaterial,
        existingRecord,
      );
    } catch (error) {
      lastError = error;
      if (!isConflict(error)) throw error;
    }
  }
  throw lastError;
}

/** Parameters of {@link mergeHistoryBackupEntriesWithKeyV2}. */
export type V2MergeHistoryBackupEntriesWithKeyParams = V2HistoryBackupRequestOptions &
  Readonly<{
    ownerUserUuid: string;
    keyMaterial: V2HistoryBackupKeyMaterial;
    primaryKeyEpochId: string;
    entries: readonly HistoryBackupEntryV2[];
    historyBackupKeyId?: string;
    newUuid?: () => string;
    now?: () => string;
  }>;

/**
 * Merge entries into the stored history using cached key material instead of the password.
 *
 * A record sealed under another KDF throws {@link V2HistoryBackupKeyMismatchError} without
 * overwriting; 409 revision conflicts retry against the latest record as in
 * {@link mergeHistoryBackupEntriesV2}.
 */
export async function mergeHistoryBackupEntriesWithKeyV2(
  params: V2MergeHistoryBackupEntriesWithKeyParams,
): Promise<HistoryBackupRecordV2> {
  const owner = normalizeOwner(params.ownerUserUuid);
  if (!owner) throw new Error("ownerUserUuid is required for the history backup API.");
  const keyMaterial = parseHistoryBackupKeyMaterialV2(params.keyMaterial);
  if (keyMaterial === null) throw new Error("history-backup: malformed key material.");
  let lastError: unknown = null;
  for (let attempt = 0; attempt < HISTORY_BACKUP_MAX_CONFLICT_RETRIES; attempt += 1) {
    try {
      const existingRecord = await fetchHistoryBackupRecordV2(params);
      return await mergeHistoryBackupEntriesWithRecord(
        { ...params, ownerUserUuid: owner },
        keyMaterial,
        existingRecord,
      );
    } catch (error) {
      lastError = error;
      if (!isConflict(error)) throw error;
    }
  }
  throw lastError;
}

/** Build one entry from the exact wire and its decrypted plaintext, then merge it. */
export async function appendHistoryBackupEntryV2(
  params: V2MergeHistoryBackupParams &
    Readonly<{
      wire: string;
      plaintext: unknown;
      createdAt?: string;
    }>,
): Promise<HistoryBackupRecordV2> {
  const entry = buildHistoryBackupEntryV2({
    wire: params.wire,
    plaintext: params.plaintext,
    createdAt: params.createdAt,
  });
  return mergeHistoryBackupEntriesV2({ ...params, entries: [entry] });
}

export type V2RotateHistoryBackupPasswordResult =
  | Readonly<{
      status: "rotated";
      record: HistoryBackupRecordV2;
      /** Fresh material derived from the new password; replaces any cached key. */
      keyMaterial: V2HistoryBackupKeyMaterial;
    }>
  | Readonly<{ status: "missing" }>;

export type V2RotateHistoryBackupPasswordParams = V2HistoryBackupRequestOptions &
  Readonly<{
    ownerUserUuid: string;
    oldPassword: string;
    newPassword: string;
    now?: () => string;
  }>;

async function rotateHistoryBackupPasswordOnce(
  params: V2RotateHistoryBackupPasswordParams,
): Promise<V2RotateHistoryBackupPasswordResult> {
  const owner = normalizeOwner(params.ownerUserUuid);
  const existing = await fetchHistoryBackupRecordV2(params);
  if (existing === null) return { status: "missing" };
  const oldKey = await deriveHistoryBackupKeyV2({
    password: params.oldPassword,
    kdf: existing.kdf,
  });
  const opened = await openHistoryBackupRecordV2({
    record: existing,
    key: oldKey,
    expectedUserUuid: owner,
  });
  const kdf = defaultKdf();
  const newKey = await deriveHistoryBackupKeyV2({ password: params.newPassword, kdf });
  const updatedAt = (params.now ?? (() => new Date().toISOString()))();
  const record = await sealHistoryBackupRecordV2({
    plaintext: opened.plaintext,
    key: newKey,
    historyRevision: existing.historyRevision + 1,
    historyBackupKeyId: existing.historyBackupKeyId,
    createdAt: existing.createdAt,
    updatedAt,
    kdf,
  });
  await uploadHistoryBackupRecordV2(record, params);
  return {
    status: "rotated",
    record,
    keyMaterial: { keyBase64Url: toBase64Url(newKey), kdf },
  };
}

/**
 * Re-seal the stored encrypted history from the old account password to the new one.
 *
 * The server record stays opaque: opening proves the old password, and the new seal uses a fresh
 * Argon2id salt. A 409 conflict re-reads the latest record and retries; a missing record reports
 * `missing` so a password change without history stays a valid account operation.
 */
export async function rotateHistoryBackupPasswordV2(
  params: V2RotateHistoryBackupPasswordParams,
): Promise<V2RotateHistoryBackupPasswordResult> {
  const owner = normalizeOwner(params.ownerUserUuid);
  if (!owner) throw new Error("ownerUserUuid is required for the history backup API.");
  let lastError: unknown = null;
  for (let attempt = 0; attempt < HISTORY_BACKUP_MAX_CONFLICT_RETRIES; attempt += 1) {
    try {
      return await rotateHistoryBackupPasswordOnce({ ...params, ownerUserUuid: owner });
    } catch (error) {
      lastError = error;
      if (!isConflict(error)) throw error;
    }
  }
  throw lastError;
}
