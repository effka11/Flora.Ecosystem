/**
 * Strict readers of the public v2 account identity (`fscp_v2.md` §9).
 *
 * The v2 safety number hashes both `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` identity pairs, so
 * web and mobile clients extract the peer identity from an `fscp2:` wire and the own identity from
 * the `UserDeviceKey` bundle. Both readers expose public halves only: no private key and no
 * signature is read, and every malformed input resolves to `null` instead of throwing.
 */

import { FSCP_WIRE_PREFIX_V2 } from "./constants.js";
import { FSCP_V2_MAX_WIRE_CHARS } from "./wire_v2.js";

/** Public account identity half of a `UserDeviceKey` bundle. */
export type V2AccountIdentityPublic = Readonly<{
  userUuid: string;
  keyEpochId: string;
  ed25519PublicKeyBase64Url: string;
  mlDsa65PublicKeyBase64Url: string;
}>;

/** Ed25519 account identity public key length (`fscp_v2.md` §3). */
const ED25519_PUBLIC_KEY_BYTES = 32;
/** ML-DSA-65 account identity public key length (`fscp_v2.md` §3). */
const ML_DSA_65_PUBLIC_KEY_BYTES = 1952;
/** `uuid::Uuid` canonical text form as the Rust bundle reader accepts it. */
const CANONICAL_UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** Strict unpadded base64url alphabet; `=` is rejected like `decode_base64url_strict_v2`. */
const BASE64URL_RE = /^[A-Za-z0-9_-]+$/;

const utf8Decoder = new TextDecoder();

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Decodes a padded or unpadded base64url body; `null` on an invalid alphabet or length. */
function decodeBase64Url(body: string): string | null {
  // Hermes has no Buffer; `atob` exists in both Hermes and Node 20.
  const base64 = body.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
  try {
    return atob(padded);
  } catch {
    return null;
  }
}

/** Lowercase canonical 8-4-4-4-12 UUID; surrounding whitespace or upper case makes it `null`. */
function readCanonicalUuid(value: unknown): string | null {
  if (typeof value !== "string") return null;
  if (value !== value.trim().toLowerCase()) return null;
  return CANONICAL_UUID_RE.test(value) ? value : null;
}

/** Strict unpadded base64url decoded to exactly `expectedLen` bytes; `null` on any mismatch. */
function readBase64UrlBytes(value: unknown, expectedLen: number): Uint8Array | null {
  if (typeof value !== "string" || !BASE64URL_RE.test(value)) return null;
  const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
  let binary: string;
  try {
    binary = atob(padded);
  } catch {
    return null;
  }
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes.length === expectedLen ? bytes : null;
}

/** Shared shape check of a `UserDeviceKey` bundle's public identity fields. */
function readIdentityFromBundle(bundle: unknown): V2AccountIdentityPublic | null {
  if (!isRecord(bundle)) return null;

  const userUuid = readCanonicalUuid(bundle.userUuid);
  const keyEpochId = readCanonicalUuid(bundle.keyEpochId);
  if (userUuid === null || keyEpochId === null) return null;

  const accountIdentity = bundle.accountIdentity;
  if (!isRecord(accountIdentity)) return null;

  const ed25519PublicKey = accountIdentity.ed25519PublicKeyBase64Url;
  const mlDsa65PublicKey = accountIdentity.mlDsa65PublicKeyBase64Url;
  if (
    typeof ed25519PublicKey !== "string" ||
    readBase64UrlBytes(ed25519PublicKey, ED25519_PUBLIC_KEY_BYTES) === null
  ) {
    return null;
  }
  if (
    typeof mlDsa65PublicKey !== "string" ||
    readBase64UrlBytes(mlDsa65PublicKey, ML_DSA_65_PUBLIC_KEY_BYTES) === null
  ) {
    return null;
  }

  return {
    userUuid,
    keyEpochId,
    ed25519PublicKeyBase64Url: ed25519PublicKey,
    mlDsa65PublicKeyBase64Url: mlDsa65PublicKey,
  };
}

/**
 * Own public account identity from a local `UserDeviceKey` bundle.
 *
 * `bundle` is the copy carried by `FscpV2Facade.deviceBundle()`, which holds `userUuid`,
 * `keyEpochId` and `accountIdentity`. Returns `null` when any field is missing or fails the
 * canonical UUID / strict base64url / key-length checks.
 */
export function readV2DeviceBundleIdentity(
  bundle: Record<string, unknown>,
): V2AccountIdentityPublic | null {
  return readIdentityFromBundle(bundle);
}

/**
 * Peer public account identity from an `fscp2:` wire.
 *
 * The envelope must carry an object `senderDeviceKeyBundle`; an established session sends `null`
 * because the bundle only travels with the handshake, so such a wire resolves to `null`. A
 * non-empty top-level `senderUserUuid` must match the bundle `userUuid`. A wire longer than
 * `FSCP_V2_MAX_WIRE_CHARS` resolves to `null` before base64 decode. The function never throws.
 */
export function readV2WireSenderIdentity(wire: string): V2AccountIdentityPublic | null {
  if (typeof wire !== "string") return null;
  const trimmed = wire.trim();
  if (trimmed.length > FSCP_V2_MAX_WIRE_CHARS) return null;
  if (!trimmed.startsWith(FSCP_WIRE_PREFIX_V2)) return null;

  const body = decodeBase64Url(trimmed.slice(FSCP_WIRE_PREFIX_V2.length));
  if (body === null) return null;

  let parsed: unknown;
  try {
    const bytes = Uint8Array.from(body, (char) => char.charCodeAt(0));
    parsed = JSON.parse(utf8Decoder.decode(bytes));
  } catch {
    return null;
  }

  if (!isRecord(parsed)) return null;
  const bundle = parsed.senderDeviceKeyBundle;
  if (!isRecord(bundle)) return null;

  const identity = readIdentityFromBundle(bundle);
  if (identity === null) return null;

  const sender = parsed.senderUserUuid;
  if (sender !== undefined && sender !== null && sender !== "") {
    const senderUserUuid = readCanonicalUuid(sender);
    if (senderUserUuid === null || senderUserUuid !== identity.userUuid) return null;
  }

  return identity;
}
