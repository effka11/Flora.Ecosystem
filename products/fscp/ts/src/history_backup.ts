/**
 * Encrypted message-history backup v2 (`fscp_v2.md` §10.5).
 *
 * The key backup restores root keys and ratchet sessions, but not per-message `bodyKey`
 * (own sends are not recipients of their own wire, §6.3) and not device-bound pre-key
 * material of lost devices (D58). This format carries normalized message plaintexts the
 * client has already decrypted, so another device of the same account can read the
 * history after it obtains the account backup material.
 *
 * Security invariants:
 * - the server stores only the opaque outer record; it never receives plaintext, the key
 *   or the account password;
 * - `historyKey = Argon2id(password = UTF8(account password), salt)`, exact UTF-8 without
 *   normalization (same D72 principle as key backup, separate AAD domain);
 * - AAD binds owner, revision, key id, primary epoch and KDF/AEAD metadata;
 * - the client rejects unknown fields, malformed ids, KDF below/above the bounded window,
 *   entries over the limits and any authentication failure before using the data.
 */

import { sha256 } from "@noble/hashes/sha2.js";
import { fromBase64Url, utf8Bytes } from "./base64url.js";
import { canonicalJson } from "./canonical_json.js";
import {
  normalizeFscpMessagePlaintext,
  type FscpMessagePlaintext,
} from "./envelope.js";
import { deriveKeyArgon2id, getSodium } from "./sodium.js";
import { toBase64Url } from "./unlock_flow.js";

/** AAD domain of the history backup v2 outer record (§10.5). */
export const FSCP_V2_HISTORY_BACKUP_DOMAIN = "flora.messaging.history-backup.v2";
/** Outer `version` / `historyFormatVersion` and plaintext `version` (§10.5). */
export const FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION = 2;
/** Outer record cap in canonical JSON UTF-8 bytes (server-enforced). */
export const FSCP_V2_MAX_HISTORY_BACKUP_BYTES = 8 * 1024 * 1024;
/** Plaintext cap in canonical JSON UTF-8 bytes (client-enforced and checked on open). */
export const FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES = 4 * 1024 * 1024;
/** Maximum number of plaintext entries in one history backup. */
export const FSCP_V2_MAX_HISTORY_ENTRIES = 4096;
/** History KDF minimums (§10.5; same Argon2id baseline as key backup D72). */
export const FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB = 65_536;
export const FSCP_V2_HISTORY_KDF_MIN_ITERATIONS = 3;
export const FSCP_V2_HISTORY_KDF_MIN_PARALLELISM = 1;
/** Upper bounds protect the client from a malicious server choosing a memory bomb KDF. */
export const FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB = 262_144;
export const FSCP_V2_HISTORY_KDF_MAX_ITERATIONS = 16;
/** Fixed parallelism of the client Argon2id KDF (libsodium `crypto_pwhash`). */
export const FSCP_V2_HISTORY_KDF_PARALLELISM = 1;
export const FSCP_V2_HISTORY_SALT_BYTES = 16;
export const FSCP_V2_HISTORY_KEY_BYTES = 32;
export const FSCP_V2_HISTORY_NONCE_BYTES = 24;

const UUID_LOWER_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const BASE64URL_RE = /^[A-Za-z0-9_-]+$/;

export type HistoryBackupKdfParamsV2 = Readonly<{
  name: "argon2id";
  memoryKiB: number;
  iterations: number;
  parallelism: number;
  saltBase64Url: string;
}>;

export type HistoryBackupAeadParamsV2 = Readonly<{
  name: "xchacha20-poly1305";
  nonceBase64Url: string;
}>;

/** One decrypted message captured for another device of the same account. */
export type HistoryBackupEntryV2 = Readonly<{
  /**
   * `b64u(SHA-256(UTF8(exact wire)))`; identifies the message uniquely across devices.
   * The wire is `fscp2`, or a legacy `fscp1` wire whose plaintext a device that still held v1
   * material opened before the cutover removed v1 key transfer.
   */
  wireHashBase64Url: string;
  /** Message `clientCreatedAt` (or the capturing time when absent); ordering/prune key. */
  createdAt: string;
  /** Normalized message plaintext (`FscpMessagePlaintext`, v1 block shape). */
  plaintext: FscpMessagePlaintext;
}>;

/** Decrypted content of one history backup record. */
export type HistoryBackupPlaintextV2 = Readonly<{
  version: 2;
  userUuid: string;
  primaryKeyEpochId: string;
  entries: HistoryBackupEntryV2[];
}>;

/** Opaque outer record stored on the server (§10.5). */
export type HistoryBackupRecordV2 = Readonly<{
  version: 2;
  historyFormatVersion: 2;
  historyRevision: number;
  historyBackupKeyId: string;
  userUuid: string;
  primaryKeyEpochId: string;
  kdf: HistoryBackupKdfParamsV2;
  aead: HistoryBackupAeadParamsV2;
  ciphertextBase64Url: string;
  createdAt: string;
  updatedAt: string;
}>;

export type FscpHistoryBackupErrorCode =
  | "malformed_record"
  | "unsupported_version"
  | "kdf_not_allowed"
  | "too_large"
  | "decrypt_failed"
  | "malformed_plaintext"
  | "limit_exceeded"
  | "owner_mismatch"
  | "epoch_mismatch";

/** Closed failure of history-backup sealing/opening/validation. */
export class FscpHistoryBackupError extends Error {
  readonly code: FscpHistoryBackupErrorCode;

  constructor(code: FscpHistoryBackupErrorCode, message: string) {
    super(message);
    this.name = "FscpHistoryBackupError";
    this.code = code;
  }
}

export function isFscpHistoryBackupError(error: unknown): error is FscpHistoryBackupError {
  return error instanceof FscpHistoryBackupError;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isLowerUuid(value: unknown): value is string {
  return typeof value === "string" && UUID_LOWER_RE.test(value);
}

function requireLowerUuid(value: unknown, field: string): string {
  if (!isLowerUuid(value)) {
    throw new FscpHistoryBackupError("malformed_record", `${field} must be a lowercase UUID.`);
  }
  return value;
}

function requireTimestamp(value: unknown, field: string, code: FscpHistoryBackupErrorCode = "malformed_record"): string {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > 64 ||
    value.trim() !== value
  ) {
    throw new FscpHistoryBackupError(code, `${field} must be a non-empty timestamp string.`);
  }
  return value;
}

function requireExactKeys(
  object: Record<string, unknown>,
  expected: readonly string[],
  code: FscpHistoryBackupErrorCode,
  what: string,
): void {
  const keys = Object.keys(object);
  if (keys.length !== expected.length || keys.some((key) => !expected.includes(key))) {
    throw new FscpHistoryBackupError(code, `${what} has unexpected fields.`);
  }
}

function decodeStrictBase64Url(
  value: unknown,
  field: string,
  code: FscpHistoryBackupErrorCode,
): Uint8Array {
  if (typeof value !== "string" || !BASE64URL_RE.test(value) || value.length % 4 === 1) {
    throw new FscpHistoryBackupError(code, `${field} must be unpadded base64url.`);
  }
  try {
    return fromBase64Url(value);
  } catch {
    throw new FscpHistoryBackupError(code, `${field} must be unpadded base64url.`);
  }
}

function canonicalBytes(value: unknown): Uint8Array {
  return utf8Bytes(canonicalJson(value));
}

function requireCanonicalSize(
  value: unknown,
  maxBytes: number,
  code: FscpHistoryBackupErrorCode,
  what: string,
): number {
  let bytes: Uint8Array;
  try {
    bytes = canonicalBytes(value);
  } catch {
    throw new FscpHistoryBackupError(code, `${what} is not canonical-encodable.`);
  }
  if (bytes.byteLength > maxBytes) {
    throw new FscpHistoryBackupError(code, `${what} exceeds the size limit.`);
  }
  return bytes.byteLength;
}

function validateKdf(input: {
  name: unknown;
  memoryKiB: unknown;
  iterations: unknown;
  parallelism: unknown;
  saltBase64Url: unknown;
}): HistoryBackupKdfParamsV2 {
  if (input.name !== "argon2id") {
    throw new FscpHistoryBackupError("kdf_not_allowed", "kdf.name must be argon2id.");
  }
  if (
    !Number.isInteger(input.memoryKiB) ||
    (input.memoryKiB as number) < FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB ||
    (input.memoryKiB as number) > FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB
  ) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "kdf.memoryKiB is outside the allowed window.");
  }
  if (
    !Number.isInteger(input.iterations) ||
    (input.iterations as number) < FSCP_V2_HISTORY_KDF_MIN_ITERATIONS ||
    (input.iterations as number) > FSCP_V2_HISTORY_KDF_MAX_ITERATIONS
  ) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "kdf.iterations is outside the allowed window.");
  }
  if (
    !Number.isInteger(input.parallelism) ||
    input.parallelism !== FSCP_V2_HISTORY_KDF_PARALLELISM
  ) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "kdf.parallelism must be 1.");
  }
  const salt = decodeStrictBase64Url(input.saltBase64Url, "kdf.saltBase64Url", "kdf_not_allowed");
  if (salt.byteLength !== FSCP_V2_HISTORY_SALT_BYTES) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "kdf.saltBase64Url must be 16 bytes.");
  }
  return {
    name: "argon2id",
    memoryKiB: input.memoryKiB as number,
    iterations: input.iterations as number,
    parallelism: input.parallelism as number,
    saltBase64Url: input.saltBase64Url as string,
  };
}

function validateAead(input: {
  name: unknown;
  nonceBase64Url: unknown;
}): HistoryBackupAeadParamsV2 {
  if (input.name !== "xchacha20-poly1305") {
    throw new FscpHistoryBackupError(
      "kdf_not_allowed",
      "aead.name must be xchacha20-poly1305.",
    );
  }
  const nonce = decodeStrictBase64Url(
    input.nonceBase64Url,
    "aead.nonceBase64Url",
    "kdf_not_allowed",
  );
  if (nonce.byteLength !== FSCP_V2_HISTORY_NONCE_BYTES) {
    throw new FscpHistoryBackupError(
      "kdf_not_allowed",
      "aead.nonceBase64Url must be 24 bytes.",
    );
  }
  return {
    name: "xchacha20-poly1305",
    nonceBase64Url: input.nonceBase64Url as string,
  };
}

/** AAD line of a history backup v2 record (§10.5). */
export function buildHistoryBackupAadV2(input: {
  userUuid: string;
  historyRevision: number;
  historyBackupKeyId: string;
  primaryKeyEpochId: string;
  kdf: HistoryBackupKdfParamsV2;
  aeadName: string;
}): string {
  return [
    FSCP_V2_HISTORY_BACKUP_DOMAIN,
    input.userUuid,
    String(input.historyRevision),
    input.historyBackupKeyId,
    input.primaryKeyEpochId,
    input.kdf.name,
    String(input.kdf.memoryKiB),
    String(input.kdf.iterations),
    String(input.kdf.parallelism),
    input.kdf.saltBase64Url,
    input.aeadName,
  ].join(" | ");
}

/** `b64u(SHA-256(UTF8(exact wire)))` — cross-device identity of one message. */
export function historyWireHashV2(wire: string): string {
  const trimmed = wire.trim();
  if (trimmed.length === 0) {
    throw new FscpHistoryBackupError("malformed_plaintext", "wire is empty.");
  }
  return toBase64Url(sha256(utf8Bytes(trimmed)));
}

/** Normalize plaintext blocks once before storing them in a history entry. */
export function normalizeHistoryPlaintextV2(plaintext: unknown): FscpMessagePlaintext {
  try {
    return normalizeFscpMessagePlaintext(plaintext);
  } catch {
    throw new FscpHistoryBackupError("malformed_plaintext", "plaintext is malformed.");
  }
}

/** Build one validated history entry from an exact wire and its decrypted plaintext. */
export function buildHistoryBackupEntryV2(params: {
  wire: string;
  plaintext: unknown;
  createdAt?: string;
}): HistoryBackupEntryV2 {
  const plaintext = normalizeHistoryPlaintextV2(params.plaintext);
  const createdAt =
    params.createdAt !== undefined && params.createdAt.trim().length > 0
      ? params.createdAt.trim()
      : plaintext.clientCreatedAt.trim().length > 0
        ? plaintext.clientCreatedAt.trim()
        : new Date().toISOString();
  requireTimestamp(createdAt, "createdAt", "malformed_plaintext");
  return {
    wireHashBase64Url: historyWireHashV2(params.wire),
    createdAt,
    plaintext,
  };
}

function parseEntry(raw: unknown): HistoryBackupEntryV2 {
  if (!isRecord(raw)) {
    throw new FscpHistoryBackupError("malformed_plaintext", "entry must be an object.");
  }
  requireExactKeys(
    raw,
    ["wireHashBase64Url", "createdAt", "plaintext"],
    "malformed_plaintext",
    "entry",
  );
  const wireHash = decodeStrictBase64Url(
    raw.wireHashBase64Url,
    "entry.wireHashBase64Url",
    "malformed_plaintext",
  );
  if (wireHash.byteLength !== 32) {
    throw new FscpHistoryBackupError(
      "malformed_plaintext",
      "entry.wireHashBase64Url must be 32 bytes.",
    );
  }
  if (raw.wireHashBase64Url !== toBase64Url(wireHash)) {
    throw new FscpHistoryBackupError(
      "malformed_plaintext",
      "entry.wireHashBase64Url is not canonical.",
    );
  }
  const createdAt = requireTimestamp(raw.createdAt, "entry.createdAt", "malformed_plaintext");
  const plaintext = normalizeHistoryPlaintextV2(raw.plaintext);
  return {
    wireHashBase64Url: raw.wireHashBase64Url,
    createdAt,
    plaintext,
  };
}

function validatePlaintextV2(
  raw: unknown,
  expected: { userUuid?: string; primaryKeyEpochId?: string },
): HistoryBackupPlaintextV2 {
  if (!isRecord(raw)) {
    throw new FscpHistoryBackupError("malformed_plaintext", "history plaintext must be an object.");
  }
  requireExactKeys(
    raw,
    ["version", "userUuid", "primaryKeyEpochId", "entries"],
    "malformed_plaintext",
    "history plaintext",
  );
  if (raw.version !== FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION) {
    throw new FscpHistoryBackupError(
      "unsupported_version",
      "history plaintext version must be 2.",
    );
  }
  const userUuid = requireLowerUuid(raw.userUuid, "userUuid");
  const primaryKeyEpochId = requireLowerUuid(raw.primaryKeyEpochId, "primaryKeyEpochId");
  if (expected.userUuid !== undefined && userUuid !== expected.userUuid.toLowerCase()) {
    throw new FscpHistoryBackupError("owner_mismatch", "history backup belongs to another account.");
  }
  if (
    expected.primaryKeyEpochId !== undefined &&
    primaryKeyEpochId !== expected.primaryKeyEpochId.toLowerCase()
  ) {
    throw new FscpHistoryBackupError(
      "epoch_mismatch",
      "history backup belongs to another primary epoch.",
    );
  }
  if (!Array.isArray(raw.entries)) {
    throw new FscpHistoryBackupError("malformed_plaintext", "entries must be an array.");
  }
  if (raw.entries.length > FSCP_V2_MAX_HISTORY_ENTRIES) {
    throw new FscpHistoryBackupError("limit_exceeded", "history entry count exceeds the limit.");
  }
  const entries: HistoryBackupEntryV2[] = [];
  const seen = new Set<string>();
  for (const item of raw.entries) {
    const entry = parseEntry(item);
    if (seen.has(entry.wireHashBase64Url)) {
      throw new FscpHistoryBackupError("malformed_plaintext", "duplicate history entry.");
    }
    seen.add(entry.wireHashBase64Url);
    entries.push(entry);
  }
  return {
    version: 2,
    userUuid,
    primaryKeyEpochId,
    entries,
  };
}

function parseRecord(raw: unknown): HistoryBackupRecordV2 {
  if (!isRecord(raw)) {
    throw new FscpHistoryBackupError("malformed_record", "history record must be an object.");
  }
  requireExactKeys(
    raw,
    [
      "version",
      "historyFormatVersion",
      "historyRevision",
      "historyBackupKeyId",
      "userUuid",
      "primaryKeyEpochId",
      "kdf",
      "aead",
      "ciphertextBase64Url",
      "createdAt",
      "updatedAt",
    ],
    "malformed_record",
    "history record",
  );
  if (raw.version !== FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION) {
    throw new FscpHistoryBackupError("unsupported_version", "history record version must be 2.");
  }
  if (raw.historyFormatVersion !== FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION) {
    throw new FscpHistoryBackupError(
      "unsupported_version",
      "historyFormatVersion must be 2.",
    );
  }
  if (
    !Number.isInteger(raw.historyRevision) ||
    (raw.historyRevision as number) < 1 ||
    (raw.historyRevision as number) > Number.MAX_SAFE_INTEGER
  ) {
    throw new FscpHistoryBackupError("malformed_record", "historyRevision must be a positive integer.");
  }
  const historyBackupKeyId = requireLowerUuid(raw.historyBackupKeyId, "historyBackupKeyId");
  const userUuid = requireLowerUuid(raw.userUuid, "userUuid");
  const primaryKeyEpochId = requireLowerUuid(raw.primaryKeyEpochId, "primaryKeyEpochId");
  if (!isRecord(raw.kdf)) {
    throw new FscpHistoryBackupError("malformed_record", "kdf must be an object.");
  }
  requireExactKeys(
    raw.kdf,
    ["name", "memoryKiB", "iterations", "parallelism", "saltBase64Url"],
    "malformed_record",
    "kdf",
  );
  const kdf = validateKdf({
    name: raw.kdf.name,
    memoryKiB: raw.kdf.memoryKiB,
    iterations: raw.kdf.iterations,
    parallelism: raw.kdf.parallelism,
    saltBase64Url: raw.kdf.saltBase64Url,
  });
  if (!isRecord(raw.aead)) {
    throw new FscpHistoryBackupError("malformed_record", "aead must be an object.");
  }
  requireExactKeys(raw.aead, ["name", "nonceBase64Url"], "malformed_record", "aead");
  const aead = validateAead({
    name: raw.aead.name,
    nonceBase64Url: raw.aead.nonceBase64Url,
  });
  decodeStrictBase64Url(raw.ciphertextBase64Url, "ciphertextBase64Url", "malformed_record");
  const createdAt = requireTimestamp(raw.createdAt, "createdAt");
  const updatedAt = requireTimestamp(raw.updatedAt, "updatedAt");
  requireCanonicalSize(raw, FSCP_V2_MAX_HISTORY_BACKUP_BYTES, "too_large", "history record");
  return {
    version: 2,
    historyFormatVersion: 2,
    historyRevision: raw.historyRevision as number,
    historyBackupKeyId,
    userUuid,
    primaryKeyEpochId,
    kdf,
    aead,
    ciphertextBase64Url: raw.ciphertextBase64Url as string,
    createdAt,
    updatedAt,
  };
}

/**
 * Default Argon2id parameters of a brand-new history record (§10.5).
 *
 * The salt is derived from the normalized owner UUID so every device of the account that
 * derives a history key before any record exists derives the same `historyKey`: whichever
 * device uploads first creates the record, and the others open it with their cached
 * material. Once a record exists, clients always derive from `record.kdf`.
 */
export function defaultHistoryBackupKdfV2(ownerUserUuid: string): HistoryBackupKdfParamsV2 {
  const owner = requireLowerUuid(ownerUserUuid.trim().toLowerCase(), "userUuid");
  const digest = sha256(
    utf8Bytes(`flora.fscp.v2.history-backup.default-kdf.v1 | ${owner}`),
  );
  return {
    name: "argon2id",
    memoryKiB: FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
    iterations: FSCP_V2_HISTORY_KDF_MIN_ITERATIONS,
    parallelism: FSCP_V2_HISTORY_KDF_PARALLELISM,
    saltBase64Url: toBase64Url(digest.slice(0, FSCP_V2_HISTORY_SALT_BYTES)),
  };
}

/** Derive the 32-byte history key from the user-entered account password and record KDF. */
export async function deriveHistoryBackupKeyV2(params: {
  password: string;
  kdf: Pick<HistoryBackupKdfParamsV2, "memoryKiB" | "iterations" | "parallelism" | "saltBase64Url">;
}): Promise<Uint8Array> {
  if (params.password.length === 0) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "account password is required.");
  }
  const kdf = validateKdf({
    name: "argon2id",
    memoryKiB: params.kdf.memoryKiB,
    iterations: params.kdf.iterations,
    parallelism: params.kdf.parallelism,
    saltBase64Url: params.kdf.saltBase64Url,
  });
  return deriveKeyArgon2id({
    passwordBytes: utf8Bytes(params.password),
    salt: fromBase64Url(kdf.saltBase64Url),
    memoryKiB: kdf.memoryKiB,
    iterations: kdf.iterations,
    keyLen: FSCP_V2_HISTORY_KEY_BYTES,
  });
}

/** Ordered merge: existing entries win duplicates; newest entries kept within limits. */
export function mergeHistoryBackupPlaintextV2(params: {
  userUuid: string;
  primaryKeyEpochId: string;
  existing: readonly HistoryBackupEntryV2[];
  incoming: readonly HistoryBackupEntryV2[];
  maxEntries?: number;
  maxPlaintextBytes?: number;
}): HistoryBackupPlaintextV2 {
  const userUuid = requireLowerUuid(params.userUuid, "userUuid");
  const primaryKeyEpochId = requireLowerUuid(params.primaryKeyEpochId, "primaryKeyEpochId");
  const maxEntries = params.maxEntries ?? FSCP_V2_MAX_HISTORY_ENTRIES;
  const maxPlaintextBytes = params.maxPlaintextBytes ?? FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES;
  const byHash = new Map<string, HistoryBackupEntryV2>();
  for (const entry of params.existing) {
    byHash.set(entry.wireHashBase64Url, entry);
  }
  for (const entry of params.incoming) {
    if (!byHash.has(entry.wireHashBase64Url)) {
      byHash.set(entry.wireHashBase64Url, entry);
    }
  }
  // Deterministic order for pruning: oldest first, tie by wire hash.
  const ordered = [...byHash.values()].sort((a, b) => {
    if (a.createdAt !== b.createdAt) return a.createdAt < b.createdAt ? -1 : 1;
    if (a.wireHashBase64Url !== b.wireHashBase64Url) {
      return a.wireHashBase64Url < b.wireHashBase64Url ? -1 : 1;
    }
    return 0;
  });
  let kept = ordered.slice(Math.max(0, ordered.length - maxEntries));
  const build = (entries: HistoryBackupEntryV2[]): HistoryBackupPlaintextV2 => ({
    version: 2,
    userUuid,
    primaryKeyEpochId,
    entries,
  });
  const sizeOf = (entries: HistoryBackupEntryV2[]): number =>
    canonicalBytes(build(entries)).byteLength;
  while (kept.length > 0 && sizeOf(kept) > maxPlaintextBytes) {
    kept = kept.slice(1);
  }
  return build(kept);
}

/** Seal one history plaintext into the outer opaque record (§10.5). */
export async function sealHistoryBackupRecordV2(params: {
  plaintext: HistoryBackupPlaintextV2;
  key: Uint8Array;
  historyRevision: number;
  historyBackupKeyId: string;
  createdAt: string;
  updatedAt: string;
  kdf: HistoryBackupKdfParamsV2;
  nonce?: Uint8Array;
}): Promise<HistoryBackupRecordV2> {
  if (params.key.byteLength !== FSCP_V2_HISTORY_KEY_BYTES) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "history key must be 32 bytes.");
  }
  if (
    !Number.isInteger(params.historyRevision) ||
    params.historyRevision < 1 ||
    params.historyRevision > Number.MAX_SAFE_INTEGER
  ) {
    throw new FscpHistoryBackupError("malformed_record", "historyRevision must be a positive integer.");
  }
  const historyBackupKeyId = requireLowerUuid(
    params.historyBackupKeyId,
    "historyBackupKeyId",
  );
  const createdAt = requireTimestamp(params.createdAt, "createdAt");
  const updatedAt = requireTimestamp(params.updatedAt, "updatedAt");
  const kdf = validateKdf({ ...params.kdf });
  const plaintext = validatePlaintextV2(params.plaintext, {
    userUuid: params.plaintext.userUuid,
    primaryKeyEpochId: params.plaintext.primaryKeyEpochId,
  });
  const plaintextBytes = canonicalBytes(plaintext);
  if (plaintextBytes.byteLength > FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES) {
    throw new FscpHistoryBackupError("limit_exceeded", "history plaintext exceeds the size limit.");
  }
  const sodium = await getSodium();
  const nonce =
    params.nonce !== undefined
      ? new Uint8Array(params.nonce)
      : sodium.randombytes_buf(FSCP_V2_HISTORY_NONCE_BYTES);
  if (nonce.byteLength !== FSCP_V2_HISTORY_NONCE_BYTES) {
    throw new FscpHistoryBackupError("malformed_record", "aead nonce must be 24 bytes.");
  }
  const aeadName = "xchacha20-poly1305";
  const aad = buildHistoryBackupAadV2({
    userUuid: plaintext.userUuid,
    historyRevision: params.historyRevision,
    historyBackupKeyId,
    primaryKeyEpochId: plaintext.primaryKeyEpochId,
    kdf,
    aeadName,
  });
  const ciphertext = sodium.crypto_aead_xchacha20poly1305_ietf_encrypt(
    plaintextBytes,
    aad,
    null,
    nonce,
    params.key,
  );
  const record: HistoryBackupRecordV2 = {
    version: 2,
    historyFormatVersion: 2,
    historyRevision: params.historyRevision,
    historyBackupKeyId,
    userUuid: plaintext.userUuid,
    primaryKeyEpochId: plaintext.primaryKeyEpochId,
    kdf,
    aead: { name: aeadName, nonceBase64Url: toBase64Url(nonce) },
    ciphertextBase64Url: toBase64Url(ciphertext),
    createdAt,
    updatedAt,
  };
  requireCanonicalSize(record, FSCP_V2_MAX_HISTORY_BACKUP_BYTES, "too_large", "history record");
  return record;
}

/** Parse and validate an outer record received from the server or storage. */
export function parseHistoryBackupRecordV2(raw: unknown): HistoryBackupRecordV2 {
  return parseRecord(raw);
}

/** Open and validate a history record; rejects wrong key, tamper and malformed content. */
export async function openHistoryBackupRecordV2(params: {
  record: unknown;
  key: Uint8Array;
  expectedUserUuid?: string;
  expectedPrimaryKeyEpochId?: string;
}): Promise<{ record: HistoryBackupRecordV2; plaintext: HistoryBackupPlaintextV2 }> {
  if (params.key.byteLength !== FSCP_V2_HISTORY_KEY_BYTES) {
    throw new FscpHistoryBackupError("kdf_not_allowed", "history key must be 32 bytes.");
  }
  const record = parseRecord(params.record);
  if (
    params.expectedUserUuid !== undefined &&
    record.userUuid !== params.expectedUserUuid.toLowerCase()
  ) {
    throw new FscpHistoryBackupError("owner_mismatch", "history backup belongs to another account.");
  }
  if (
    params.expectedPrimaryKeyEpochId !== undefined &&
    record.primaryKeyEpochId !== params.expectedPrimaryKeyEpochId.toLowerCase()
  ) {
    throw new FscpHistoryBackupError(
      "epoch_mismatch",
      "history backup belongs to another primary epoch.",
    );
  }
  const sodium = await getSodium();
  const aad = buildHistoryBackupAadV2({
    userUuid: record.userUuid,
    historyRevision: record.historyRevision,
    historyBackupKeyId: record.historyBackupKeyId,
    primaryKeyEpochId: record.primaryKeyEpochId,
    kdf: record.kdf,
    aeadName: record.aead.name,
  });
  let plaintextBytes: Uint8Array;
  try {
    plaintextBytes = sodium.crypto_aead_xchacha20poly1305_ietf_decrypt(
      null,
      fromBase64Url(record.ciphertextBase64Url),
      aad,
      fromBase64Url(record.aead.nonceBase64Url),
      params.key,
    );
  } catch {
    throw new FscpHistoryBackupError(
      "decrypt_failed",
      "history backup authentication failed.",
    );
  }
  if (plaintextBytes.byteLength > FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES) {
    throw new FscpHistoryBackupError("limit_exceeded", "history plaintext exceeds the size limit.");
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(new TextDecoder().decode(plaintextBytes));
  } catch {
    throw new FscpHistoryBackupError("malformed_plaintext", "history plaintext is not JSON.");
  }
  const plaintext = validatePlaintextV2(parsed, {
    userUuid: record.userUuid,
    primaryKeyEpochId: record.primaryKeyEpochId,
  });
  return { record, plaintext };
}

/** Find one stored entry by the exact wire hash. */
export function findHistoryBackupEntryV2(
  entries: readonly HistoryBackupEntryV2[],
  wireHashBase64Url: string,
): HistoryBackupEntryV2 | null {
  return entries.find((entry) => entry.wireHashBase64Url === wireHashBase64Url) ?? null;
}
