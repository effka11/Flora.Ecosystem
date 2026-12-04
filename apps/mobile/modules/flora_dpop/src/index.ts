/**
 * RFC 9449 DPoP proof builder over a device-bound P-256 key.
 *
 * The private key never leaves the OS keystore: the native module (Android Keystore / iOS
 * Secure Enclave) signs the JWS signing input and returns only the signature. This wrapper
 * validates caller input, assembles the proof and maps native error codes, so native error
 * text never reaches callers or logs.
 */
import { requireOptionalNativeModule } from "expo-modules-core";

export type DpopPublicKey = {
  x: string;
  y: string;
  jkt: string;
};

export type DpopProofInput = {
  htm: string;
  htu: string;
  accessToken?: string | null;
};

export const DPOP_ERROR_CODES = {
  unavailable: "dpop_unavailable",
  keyMissing: "dpop_key_missing",
  signingFailed: "dpop_signing_failed",
  invalidInput: "dpop_invalid_input",
} as const;

export type DpopErrorCode = (typeof DPOP_ERROR_CODES)[keyof typeof DPOP_ERROR_CODES];

const ERROR_MESSAGES: Record<DpopErrorCode, string> = {
  [DPOP_ERROR_CODES.unavailable]: "DPoP is not available on this device.",
  [DPOP_ERROR_CODES.keyMissing]: "The DPoP device key does not exist.",
  [DPOP_ERROR_CODES.signingFailed]: "The DPoP proof could not be signed.",
  [DPOP_ERROR_CODES.invalidInput]: "The DPoP proof input is invalid.",
};

export class FloraDpopError extends Error {
  readonly code: DpopErrorCode;

  constructor(code: DpopErrorCode, message: string = ERROR_MESSAGES[code]) {
    super(message);
    this.name = "FloraDpopError";
    this.code = code;
  }
}

/**
 * Raw native contract. The wrapper relies only on these methods and on the error `code`:
 * native error messages may carry device details and must not reach logs or callers.
 */
export type FloraDpopNativeModule = {
  isAvailable(): Promise<boolean>;
  ensureKey(): Promise<unknown>;
  sign(signingInput: string): Promise<unknown>;
  accessTokenHash(accessToken: string): Promise<unknown>;
  sha256Base64Url(input: string): Promise<unknown>;
  deleteKey(): Promise<boolean>;
};

export type FloraDpop = {
  isAvailable(): Promise<boolean>;
  ensureKey(): Promise<DpopPublicKey>;
  signProof(input: DpopProofInput): Promise<string>;
  deleteKey(): Promise<boolean>;
};

/** Base64url unpadded SHA-256 of a UTF-8 string, supplied by the native module. */
export type DpopSha256 = (input: string) => string | Promise<string>;

const NATIVE_MODULE_NAME = "FloraDpop";

const DPOP_PROOF_TYP = "dpop+jwt";
const DPOP_PROOF_ALG = "ES256";
const DPOP_PROOF_CURVE = "P-256";
const COORDINATE_LENGTH = 32;
const SHA256_LENGTH = 32;

const BASE64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const BASE64_LOOKUP: ReadonlyMap<string, number> = new Map(
  Array.from(BASE64_ALPHABET, (char, index) => [char, index] as const),
);

const BASE64URL_PATTERN = /^[A-Za-z0-9_-]+$/;

const KNOWN_ERROR_CODES: ReadonlySet<string> = new Set(Object.values(DPOP_ERROR_CODES));

function invalidInput(): FloraDpopError {
  return new FloraDpopError(DPOP_ERROR_CODES.invalidInput);
}

export function base64UrlEncode(bytes: Uint8Array): string {
  let output = "";
  for (let index = 0; index < bytes.length; index += 3) {
    const first = bytes[index];
    const second = index + 1 < bytes.length ? bytes[index + 1] : 0;
    const third = index + 2 < bytes.length ? bytes[index + 2] : 0;
    const combined = (first << 16) | (second << 8) | third;
    output += BASE64_ALPHABET[(combined >> 18) & 0x3f];
    output += BASE64_ALPHABET[(combined >> 12) & 0x3f];
    if (index + 1 < bytes.length) {
      output += BASE64_ALPHABET[(combined >> 6) & 0x3f];
    }
    if (index + 2 < bytes.length) {
      output += BASE64_ALPHABET[combined & 0x3f];
    }
  }
  return output;
}

export function base64UrlDecode(value: string): Uint8Array {
  if (typeof value !== "string") {
    throw invalidInput();
  }
  if (value.length > 0 && !BASE64URL_PATTERN.test(value)) {
    throw invalidInput();
  }
  if (value.length % 4 === 1) {
    throw invalidInput();
  }
  const output = new Uint8Array(Math.floor((value.length * 3) / 4));
  let buffer = 0;
  let bits = 0;
  let offset = 0;
  for (const char of value) {
    const digit = BASE64_LOOKUP.get(char);
    if (digit === undefined) {
      throw invalidInput();
    }
    buffer = (buffer << 6) | digit;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      output[offset] = (buffer >> bits) & 0xff;
      offset += 1;
    }
  }
  // Trailing bits of an unpadded base64url value must be zero, matching the canonical decoder.
  if (bits > 0 && (buffer & ((1 << bits) - 1)) !== 0) {
    throw invalidInput();
  }
  return output.subarray(0, offset);
}

/**
 * Converts an X9.62 DER ECDSA signature into the 64-byte R || S form expected by JWS (ES256).
 */
export function derEcdsaToJose(der: Uint8Array): Uint8Array {
  let offset = 0;

  const readTag = (expected: number): void => {
    if (offset >= der.length || der[offset] !== expected) {
      throw invalidInput();
    }
    offset += 1;
  };

  const readLength = (): number => {
    if (offset >= der.length) {
      throw invalidInput();
    }
    const first = der[offset];
    offset += 1;
    if (first < 0x80) {
      return first;
    }
    const count = first & 0x7f;
    if (count === 0 || count > 2 || offset + count > der.length) {
      throw invalidInput();
    }
    let length = 0;
    for (let index = 0; index < count; index += 1) {
      length = (length << 8) | der[offset];
      offset += 1;
    }
    return length;
  };

  const readInteger = (): Uint8Array => {
    readTag(0x02);
    const length = readLength();
    if (length === 0 || offset + length > der.length) {
      throw invalidInput();
    }
    let start = offset;
    const end = offset + length;
    offset = end;
    if (der[start] === 0x00) {
      if (length === 1 || der[start + 1] < 0x80) {
        throw invalidInput();
      }
      start += 1;
    } else if ((der[start] & 0x80) !== 0) {
      // A negative INTEGER cannot be an ECDSA signature half.
      throw invalidInput();
    }
    const significant = end - start;
    if (significant === 0 || significant > COORDINATE_LENGTH) {
      throw invalidInput();
    }
    const coordinate = new Uint8Array(COORDINATE_LENGTH);
    coordinate.set(der.subarray(start, end), COORDINATE_LENGTH - significant);
    return coordinate;
  };

  readTag(0x30);
  const sequenceLength = readLength();
  if (offset + sequenceLength !== der.length) {
    throw invalidInput();
  }
  const r = readInteger();
  const s = readInteger();
  if (offset !== der.length) {
    throw invalidInput();
  }
  const signature = new Uint8Array(2 * COORDINATE_LENGTH);
  signature.set(r, 0);
  signature.set(s, COORDINATE_LENGTH);
  return signature;
}

/**
 * RFC 7638 JWK thumbprint of a P-256 public key.
 *
 * Hermes has no synchronous SHA-256, so the digest comes from the native module through the
 * injected `sha256` callback (the same primitive exposed as `sha256Base64Url`).
 */
export async function dpopJwkThumbprint(
  jwk: { x: string; y: string },
  sha256: DpopSha256,
): Promise<string> {
  if (!isCoordinate(jwk?.x) || !isCoordinate(jwk?.y)) {
    throw invalidInput();
  }
  const canonical = `{"crv":"${DPOP_PROOF_CURVE}","kty":"EC","x":"${jwk.x}","y":"${jwk.y}"}`;
  const digest = await sha256(canonical);
  if (!isSha256Base64Url(digest)) {
    throw invalidInput();
  }
  return digest;
}

const URI_UNSAFE_CHARACTERS: ReadonlySet<string> = new Set([
  '"',
  "<",
  ">",
  "\\",
  "^",
  "`",
  "{",
  "|",
  "}",
]);

function isUriCharacter(code: number): boolean {
  if (code <= 0x20 || code >= 0x7f) {
    return false;
  }
  return !URI_UNSAFE_CHARACTERS.has(String.fromCharCode(code));
}

function parsePortToken(value: string): number | null {
  if (value.length === 0 || value.length > 5 || !/^[0-9]+$/.test(value)) {
    return null;
  }
  return Number(value);
}

/**
 * Mirrors `flora_auth::dpop::normalize_htu`: keeps scheme, authority and path, drops query
 * and fragment, lowercases scheme and authority and omits the default port of the scheme.
 * Returns `null` for anything that is not an absolute http(s) URI.
 */
export function normalizeHtu(raw: string): string | null {
  if (typeof raw !== "string") {
    return null;
  }
  const fragmentIndex = raw.indexOf("#");
  const withoutFragment = (fragmentIndex >= 0 ? raw.slice(0, fragmentIndex) : raw).trim();
  if (withoutFragment.length === 0) {
    return null;
  }
  for (let index = 0; index < withoutFragment.length; index += 1) {
    if (!isUriCharacter(withoutFragment.charCodeAt(index))) {
      return null;
    }
  }
  const schemeSeparator = withoutFragment.indexOf(":");
  if (schemeSeparator <= 0) {
    return null;
  }
  const scheme = withoutFragment.slice(0, schemeSeparator).toLowerCase();
  if (scheme !== "http" && scheme !== "https") {
    return null;
  }
  const remainder = withoutFragment.slice(schemeSeparator + 1);
  if (!remainder.startsWith("//")) {
    return null;
  }
  const authorityAndPath = remainder.slice(2);
  let authorityEnd = authorityAndPath.length;
  for (let index = 0; index < authorityAndPath.length; index += 1) {
    const char = authorityAndPath[index];
    if (char === "/" || char === "?") {
      authorityEnd = index;
      break;
    }
  }
  const authority = authorityAndPath.slice(0, authorityEnd);
  if (authority.length === 0 || authority.includes("@")) {
    return null;
  }
  const lowerAuthority = authority.toLowerCase();

  let port: number | null = null;
  if (lowerAuthority.startsWith("[")) {
    const closing = lowerAuthority.indexOf("]");
    if (closing <= 1) {
      return null;
    }
    const hostLiteral = lowerAuthority.slice(1, closing);
    if (!/^[0-9a-z:.]+$/.test(hostLiteral)) {
      return null;
    }
    const afterHost = lowerAuthority.slice(closing + 1);
    if (afterHost.length > 0) {
      if (!afterHost.startsWith(":")) {
        return null;
      }
      port = parsePortToken(afterHost.slice(1));
      if (port === null) {
        return null;
      }
    }
  } else {
    const colon = lowerAuthority.indexOf(":");
    if (colon >= 0) {
      const host = lowerAuthority.slice(0, colon);
      if (host.length === 0 || lowerAuthority.indexOf(":", colon + 1) >= 0) {
        return null;
      }
      port = parsePortToken(lowerAuthority.slice(colon + 1));
      if (port === null) {
        return null;
      }
    }
  }

  let authorityText = lowerAuthority;
  const defaultPort = scheme === "https" ? 443 : 80;
  if (port === defaultPort) {
    const suffix = `:${defaultPort}`;
    if (authorityText.endsWith(suffix)) {
      authorityText = authorityText.slice(0, authorityText.length - suffix.length);
    }
  }

  let path = authorityAndPath.slice(authorityEnd);
  const queryIndex = path.indexOf("?");
  if (queryIndex >= 0) {
    path = path.slice(0, queryIndex);
  }
  if (path.length === 0) {
    path = "/";
  }
  return `${scheme}://${authorityText}${path}`;
}

export function newProofId(): string {
  const cryptoObject: Crypto | undefined = globalThis.crypto;
  if (cryptoObject === undefined || typeof cryptoObject.getRandomValues !== "function") {
    throw new FloraDpopError(DPOP_ERROR_CODES.unavailable);
  }
  const bytes = new Uint8Array(16);
  cryptoObject.getRandomValues(bytes);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex: string[] = [];
  for (const byte of bytes) {
    hex.push(byte.toString(16).padStart(2, "0"));
  }
  const value = hex.join("");
  return [
    value.slice(0, 8),
    value.slice(8, 12),
    value.slice(12, 16),
    value.slice(16, 20),
    value.slice(20),
  ].join("-");
}

function readObject(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>)
    : null;
}

function isCoordinate(value: unknown): value is string {
  if (typeof value !== "string" || value.length === 0) {
    return false;
  }
  try {
    return base64UrlDecode(value).length === COORDINATE_LENGTH;
  } catch {
    return false;
  }
}

function isSha256Base64Url(value: unknown): value is string {
  if (typeof value !== "string" || value.length === 0) {
    return false;
  }
  try {
    return base64UrlDecode(value).length === SHA256_LENGTH;
  } catch {
    return false;
  }
}

function readCoordinates(value: unknown): { x: string; y: string } {
  const record = readObject(value);
  const x = record?.x;
  const y = record?.y;
  if (!isCoordinate(x) || !isCoordinate(y)) {
    throw new FloraDpopError(DPOP_ERROR_CODES.unavailable);
  }
  return { x, y };
}

function readSignatureDer(value: unknown, failureCode: DpopErrorCode): string {
  const record = readObject(value);
  const signatureDer = record?.signatureDer;
  if (typeof signatureDer !== "string" || !BASE64URL_PATTERN.test(signatureDer)) {
    throw new FloraDpopError(failureCode);
  }
  return signatureDer;
}

function readSha256(value: unknown, failureCode: DpopErrorCode): string {
  const record = readObject(value);
  const hash = record?.hash;
  if (!isSha256Base64Url(hash)) {
    throw new FloraDpopError(failureCode);
  }
  return hash;
}

function readNativeErrorCode(error: unknown): string | null {
  const record = readObject(error);
  const code = record?.code;
  return typeof code === "string" ? code : null;
}

function normalizeNativeError(error: unknown, fallbackCode: DpopErrorCode): FloraDpopError {
  if (error instanceof FloraDpopError) {
    return error;
  }
  const code = readNativeErrorCode(error);
  if (code !== null && KNOWN_ERROR_CODES.has(code)) {
    return new FloraDpopError(code as DpopErrorCode);
  }
  return new FloraDpopError(fallbackCode);
}

function normalizeHtm(value: unknown): string {
  if (typeof value !== "string") {
    throw invalidInput();
  }
  const method = value.trim().toUpperCase();
  if (method.length === 0) {
    throw invalidInput();
  }
  return method;
}

function requireHtu(value: unknown): string {
  if (typeof value !== "string") {
    throw invalidInput();
  }
  const normalized = normalizeHtu(value);
  if (normalized === null) {
    throw invalidInput();
  }
  return normalized;
}

function readAccessToken(value: unknown): string | null {
  if (value === undefined || value === null) {
    return null;
  }
  if (typeof value !== "string") {
    throw invalidInput();
  }
  return value.length === 0 ? null : value;
}

function utf8Encode(value: string): Uint8Array {
  const bytes: number[] = [];
  for (let index = 0; index < value.length; index += 1) {
    let codePoint = value.charCodeAt(index);
    if (codePoint >= 0xd800 && codePoint <= 0xdbff) {
      const next = value.charCodeAt(index + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        codePoint = 0x10000 + ((codePoint - 0xd800) << 10) + (next - 0xdc00);
        index += 1;
      } else {
        codePoint = 0xfffd;
      }
    } else if (codePoint >= 0xdc00 && codePoint <= 0xdfff) {
      codePoint = 0xfffd;
    }
    if (codePoint < 0x80) {
      bytes.push(codePoint);
    } else if (codePoint < 0x800) {
      bytes.push(0xc0 | (codePoint >> 6), 0x80 | (codePoint & 0x3f));
    } else if (codePoint < 0x10000) {
      bytes.push(
        0xe0 | (codePoint >> 12),
        0x80 | ((codePoint >> 6) & 0x3f),
        0x80 | (codePoint & 0x3f),
      );
    } else {
      bytes.push(
        0xf0 | (codePoint >> 18),
        0x80 | ((codePoint >> 12) & 0x3f),
        0x80 | ((codePoint >> 6) & 0x3f),
        0x80 | (codePoint & 0x3f),
      );
    }
  }
  return Uint8Array.from(bytes);
}

function jsonBase64Url(value: unknown): string {
  return base64UrlEncode(utf8Encode(JSON.stringify(value)));
}

function createUnavailableFloraDpop(): FloraDpop {
  return {
    async isAvailable() {
      return false;
    },
    async ensureKey() {
      throw new FloraDpopError(DPOP_ERROR_CODES.unavailable);
    },
    async signProof() {
      throw new FloraDpopError(DPOP_ERROR_CODES.unavailable);
    },
    async deleteKey() {
      return false;
    },
  };
}

/**
 * Builds the public surface over a native module. Exposed so the wrapper can be exercised with
 * a fake in unit tests; production code uses the module-level functions below.
 */
export function createFloraDpop(native: FloraDpopNativeModule | null): FloraDpop {
  if (native === null) {
    return createUnavailableFloraDpop();
  }

  const sha256Base64Url = async (input: string): Promise<string> => {
    let response: unknown;
    try {
      response = await native.sha256Base64Url(input);
    } catch (error) {
      throw normalizeNativeError(error, DPOP_ERROR_CODES.signingFailed);
    }
    return readSha256(response, DPOP_ERROR_CODES.signingFailed);
  };

  const ensureKey = async (): Promise<DpopPublicKey> => {
    let response: unknown;
    try {
      response = await native.ensureKey();
    } catch (error) {
      throw normalizeNativeError(error, DPOP_ERROR_CODES.unavailable);
    }
    const coordinates = readCoordinates(response);
    const jkt = await dpopJwkThumbprint(coordinates, sha256Base64Url);
    return { x: coordinates.x, y: coordinates.y, jkt };
  };

  return {
    async isAvailable() {
      try {
        return (await native.isAvailable()) === true;
      } catch {
        // Availability is advisory: a failing probe must not surface as a crash path.
        return false;
      }
    },

    ensureKey,

    async signProof(input) {
      if (typeof input !== "object" || input === null) {
        throw invalidInput();
      }
      const htm = normalizeHtm(input.htm);
      const htu = requireHtu(input.htu);
      const accessToken = readAccessToken(input.accessToken);

      const key = await ensureKey();

      let ath: string | null = null;
      if (accessToken !== null) {
        let response: unknown;
        try {
          response = await native.accessTokenHash(accessToken);
        } catch (error) {
          throw normalizeNativeError(error, DPOP_ERROR_CODES.signingFailed);
        }
        ath = readSha256(response, DPOP_ERROR_CODES.signingFailed);
      }

      const header = {
        typ: DPOP_PROOF_TYP,
        alg: DPOP_PROOF_ALG,
        jwk: {
          kty: "EC",
          crv: DPOP_PROOF_CURVE,
          x: key.x,
          y: key.y,
        },
      };
      const payload: Record<string, string | number> = {
        htm,
        htu,
        iat: Math.floor(Date.now() / 1000),
        jti: newProofId(),
      };
      if (ath !== null) {
        payload.ath = ath;
      }
      const signingInput = `${jsonBase64Url(header)}.${jsonBase64Url(payload)}`;

      let response: unknown;
      try {
        response = await native.sign(signingInput);
      } catch (error) {
        throw normalizeNativeError(error, DPOP_ERROR_CODES.signingFailed);
      }
      const signatureDer = readSignatureDer(response, DPOP_ERROR_CODES.signingFailed);

      let signature: Uint8Array;
      try {
        signature = derEcdsaToJose(base64UrlDecode(signatureDer));
      } catch {
        throw new FloraDpopError(DPOP_ERROR_CODES.signingFailed);
      }
      return `${signingInput}.${base64UrlEncode(signature)}`;
    },

    async deleteKey() {
      try {
        return (await native.deleteKey()) === true;
      } catch {
        // Key removal is a logout cleanup path: a failed removal is reported as `false`.
        return false;
      }
    },
  };
}

const nativeModule = requireOptionalNativeModule<FloraDpopNativeModule>(NATIVE_MODULE_NAME);
const dpop = createFloraDpop(nativeModule);

export function isDpopAvailable(): Promise<boolean> {
  return dpop.isAvailable();
}

export function ensureDpopKey(): Promise<DpopPublicKey> {
  return dpop.ensureKey();
}

export function signDpopProof(input: DpopProofInput): Promise<string> {
  return dpop.signProof(input);
}

export function deleteDpopKey(): Promise<boolean> {
  return dpop.deleteKey();
}
