/**
 * FSCP v2 media stream codec (`documents/security/fscp_v2.md` §11).
 *
 * The wire stream is `header(24) ‖ fragment…`, one
 * `crypto_secretstream_xchacha20poly1305` fragment per 64 KiB plaintext chunk.
 * Every fragment is `plaintext chunk + 17` bytes (Poly1305 tag + service byte);
 * all but the last carry `TAG_MESSAGE`, the last carries `TAG_FINAL`. The total
 * stream length is fixed by the declared plaintext `size`:
 * `24 + size + 17 * max(1, ceil(size / 65536))` — the empty file is one empty
 * `TAG_FINAL` fragment.
 */
import type { FscpMediaEncryption, FscpMediaStreamEncryptionV2 } from "./envelope.js";
import { getSodium, type SodiumModule } from "./sodium.js";

/** Media chunk size; any other value is `malformed_plaintext` (§11). */
export const FSCP_V2_MEDIA_CHUNK_SIZE = 65536;

const FSCP_V2_MEDIA_ALGORITHM = "xchacha20-poly1305-stream";
const FSCP_V2_MEDIA_ENCRYPTION_VERSION = 2;
const MEDIA_KEY_BYTES = 32;
const SECRETSTREAM_HEADER_BYTES = 24;
const SECRETSTREAM_ABYTES = 17;

export type FscpMediaStreamSealedV2 = {
  stream: Uint8Array;
  encryption: FscpMediaStreamEncryptionV2;
};

/**
 * The media codec needs the secretstream half of libsodium, which the plain
 * `libsodium-wrappers` build does not ship. `SodiumModule` keeps those members
 * optional so non-media hosts still typecheck; this narrowed view is what the
 * codec actually calls.
 */
type SecretstreamSodiumV2 = {
  crypto_secretstream_xchacha20poly1305_keygen(): Uint8Array;
  crypto_secretstream_xchacha20poly1305_init_push(key: Uint8Array): {
    state: unknown;
    header: Uint8Array;
  };
  crypto_secretstream_xchacha20poly1305_push(
    state: unknown,
    message: Uint8Array,
    additionalData: string | Uint8Array | null,
    tag: number,
  ): Uint8Array;
  crypto_secretstream_xchacha20poly1305_init_pull(header: Uint8Array, key: Uint8Array): unknown;
  crypto_secretstream_xchacha20poly1305_pull(
    state: unknown,
    ciphertext: Uint8Array,
    additionalData: string | Uint8Array | null,
  ): { message: Uint8Array; tag: number } | false;
  crypto_secretstream_xchacha20poly1305_TAG_MESSAGE: number;
  crypto_secretstream_xchacha20poly1305_TAG_FINAL: number;
  crypto_secretstream_xchacha20poly1305_HEADERBYTES: number;
  crypto_secretstream_xchacha20poly1305_ABYTES: number;
};

function requireSecretstreamV2(sodium: SodiumModule): SecretstreamSodiumV2 {
  const keygen = sodium.crypto_secretstream_xchacha20poly1305_keygen;
  const initPush = sodium.crypto_secretstream_xchacha20poly1305_init_push;
  const push = sodium.crypto_secretstream_xchacha20poly1305_push;
  const initPull = sodium.crypto_secretstream_xchacha20poly1305_init_pull;
  const pull = sodium.crypto_secretstream_xchacha20poly1305_pull;
  const tagMessage = sodium.crypto_secretstream_xchacha20poly1305_TAG_MESSAGE;
  const tagFinal = sodium.crypto_secretstream_xchacha20poly1305_TAG_FINAL;
  const headerBytes = sodium.crypto_secretstream_xchacha20poly1305_HEADERBYTES;
  const aBytes = sodium.crypto_secretstream_xchacha20poly1305_ABYTES;
  if (
    typeof keygen !== "function" ||
    typeof initPush !== "function" ||
    typeof push !== "function" ||
    typeof initPull !== "function" ||
    typeof pull !== "function" ||
    typeof tagMessage !== "number" ||
    typeof tagFinal !== "number" ||
    typeof headerBytes !== "number" ||
    typeof aBytes !== "number"
  ) {
    throw new Error(
      "FSCP media v2: crypto_secretstream_xchacha20poly1305 недоступен — " +
        "нужна sumo-сборка libsodium (libsodium-wrappers-sumo / react-native-libsodium sumo).",
    );
  }
  return {
    crypto_secretstream_xchacha20poly1305_keygen: keygen,
    crypto_secretstream_xchacha20poly1305_init_push: initPush,
    crypto_secretstream_xchacha20poly1305_push: push,
    crypto_secretstream_xchacha20poly1305_init_pull: initPull,
    crypto_secretstream_xchacha20poly1305_pull: pull,
    crypto_secretstream_xchacha20poly1305_TAG_MESSAGE: tagMessage,
    crypto_secretstream_xchacha20poly1305_TAG_FINAL: tagFinal,
    crypto_secretstream_xchacha20poly1305_HEADERBYTES: headerBytes,
    crypto_secretstream_xchacha20poly1305_ABYTES: aBytes,
  };
}

/** `max(1, ceil(size / 65536))`: empty media is one final fragment (§11). */
function mediaChunkCountV2(size: number): number {
  return Math.max(1, Math.ceil(size / FSCP_V2_MEDIA_CHUNK_SIZE));
}

/** `24 + size + 17 * max(1, ceil(size / 65536))` (§11). */
function mediaStreamLengthV2(size: number): number {
  return SECRETSTREAM_HEADER_BYTES + size + SECRETSTREAM_ABYTES * mediaChunkCountV2(size);
}

function base64Variant(sodium: SodiumModule): number {
  return sodium.base64_variants.URLSAFE_NO_PADDING;
}

function encodeBase64Url(sodium: SodiumModule, bytes: Uint8Array): string {
  return sodium.to_base64(bytes, base64Variant(sodium));
}

function decodeBase64UrlExact(
  sodium: SodiumModule,
  value: unknown,
  bytes: number,
  field: string,
): Uint8Array {
  if (typeof value !== "string") {
    throw new Error(`FSCP media v2: ${field} должен быть строкой base64url.`);
  }
  const decoded = sodium.from_base64(value.trim(), base64Variant(sodium));
  if (decoded.length !== bytes) {
    throw new Error(`FSCP media v2: ${field} должен быть ${bytes} байт.`);
  }
  return decoded;
}

/**
 * Narrow a media descriptor to the §11 v2 stream shape and validate every
 * invariant the codec depends on. Runs before any decryption so a malformed
 * descriptor never reaches libsodium.
 */
function requireStreamEncryptionV2(encryption: FscpMediaEncryption): FscpMediaStreamEncryptionV2 {
  if (encryption.algorithm !== FSCP_V2_MEDIA_ALGORITHM) {
    throw new Error("FSCP media v2: algorithm должен быть xchacha20-poly1305-stream.");
  }
  const descriptor = encryption;
  if (descriptor.version !== FSCP_V2_MEDIA_ENCRYPTION_VERSION) {
    throw new Error("FSCP media v2: version должен быть 2.");
  }
  if (descriptor.chunkSize !== FSCP_V2_MEDIA_CHUNK_SIZE) {
    throw new Error(`FSCP media v2: chunkSize должен быть ${FSCP_V2_MEDIA_CHUNK_SIZE}.`);
  }
  const size: unknown = descriptor.size;
  if (typeof size !== "number" || !Number.isSafeInteger(size) || size < 0) {
    throw new Error("FSCP media v2: size должен быть неотрицательным целым.");
  }
  return descriptor;
}

/**
 * Seal a whole §11 media stream: a fresh 32-byte key, the secretstream header,
 * 64 KiB fragments, last one `TAG_FINAL`.
 */
export async function sealFscpMediaStreamV2(plain: Uint8Array): Promise<FscpMediaStreamSealedV2> {
  const sodiumModule = await getSodium();
  const sodium = requireSecretstreamV2(sodiumModule);
  const headerBytes = sodium.crypto_secretstream_xchacha20poly1305_HEADERBYTES;
  const aBytes = sodium.crypto_secretstream_xchacha20poly1305_ABYTES;
  if (headerBytes !== SECRETSTREAM_HEADER_BYTES || aBytes !== SECRETSTREAM_ABYTES) {
    throw new Error("FSCP media v2: несовпадение констант secretstream с §11.");
  }

  const key = sodium.crypto_secretstream_xchacha20poly1305_keygen();
  if (key.length !== MEDIA_KEY_BYTES) {
    throw new Error(`FSCP media v2: key должен быть ${MEDIA_KEY_BYTES} байт.`);
  }
  const { state, header } = sodium.crypto_secretstream_xchacha20poly1305_init_push(key);
  if (header.length !== SECRETSTREAM_HEADER_BYTES) {
    throw new Error(`FSCP media v2: header должен быть ${SECRETSTREAM_HEADER_BYTES} байт.`);
  }

  const size = plain.length;
  const chunkCount = mediaChunkCountV2(size);
  const stream = new Uint8Array(mediaStreamLengthV2(size));
  stream.set(header, 0);

  let plainOffset = 0;
  let streamOffset = SECRETSTREAM_HEADER_BYTES;
  for (let index = 0; index < chunkCount; index++) {
    const finalChunk = index === chunkCount - 1;
    const chunkPlain = finalChunk ? size - plainOffset : FSCP_V2_MEDIA_CHUNK_SIZE;
    const fragment = sodium.crypto_secretstream_xchacha20poly1305_push(
      state,
      plain.subarray(plainOffset, plainOffset + chunkPlain),
      null,
      finalChunk
        ? sodium.crypto_secretstream_xchacha20poly1305_TAG_FINAL
        : sodium.crypto_secretstream_xchacha20poly1305_TAG_MESSAGE,
    );
    if (fragment.length !== chunkPlain + SECRETSTREAM_ABYTES) {
      throw new Error("FSCP media v2: libsodium вернул фрагмент неверной длины.");
    }
    stream.set(fragment, streamOffset);
    plainOffset += chunkPlain;
    streamOffset += fragment.length;
  }
  if (streamOffset !== stream.length) {
    throw new Error("FSCP media v2: длина потока разошлась с §11.");
  }

  return {
    stream,
    encryption: {
      version: FSCP_V2_MEDIA_ENCRYPTION_VERSION,
      algorithm: FSCP_V2_MEDIA_ALGORITHM,
      keyBase64Url: encodeBase64Url(sodiumModule, key),
      headerBase64Url: encodeBase64Url(sodiumModule, header),
      chunkSize: FSCP_V2_MEDIA_CHUNK_SIZE,
      size,
    },
  };
}

/**
 * Open a §11 media stream described by `encryption`.
 *
 * The stream length is checked against `size` before any fragment is
 * decrypted, non-final fragments must carry `TAG_MESSAGE`, the last one
 * `TAG_FINAL`, and the embedded header must match the descriptor header. Any
 * failure throws.
 */
export async function openFscpMediaStreamV2(
  stream: Uint8Array,
  encryption: FscpMediaEncryption,
): Promise<Uint8Array> {
  const descriptor = requireStreamEncryptionV2(encryption);
  const size = descriptor.size;
  const sodiumModule = await getSodium();
  const sodium = requireSecretstreamV2(sodiumModule);
  const headerBytes = sodium.crypto_secretstream_xchacha20poly1305_HEADERBYTES;
  const aBytes = sodium.crypto_secretstream_xchacha20poly1305_ABYTES;
  if (headerBytes !== SECRETSTREAM_HEADER_BYTES || aBytes !== SECRETSTREAM_ABYTES) {
    throw new Error("FSCP media v2: несовпадение констант secretstream с §11.");
  }

  const key = decodeBase64UrlExact(sodiumModule, descriptor.keyBase64Url, MEDIA_KEY_BYTES, "keyBase64Url");
  const header = decodeBase64UrlExact(
    sodiumModule,
    descriptor.headerBase64Url,
    SECRETSTREAM_HEADER_BYTES,
    "headerBase64Url",
  );

  const expectedLength = mediaStreamLengthV2(size);
  if (stream.length !== expectedLength) {
    throw new Error(
      `FSCP media v2: длина потока ${stream.length} не равна ${expectedLength} для size=${size}.`,
    );
  }
  for (let index = 0; index < SECRETSTREAM_HEADER_BYTES; index++) {
    if (stream[index] !== header[index]) {
      throw new Error("FSCP media v2: header потока не совпадает с дескриптором.");
    }
  }

  const state = sodium.crypto_secretstream_xchacha20poly1305_init_pull(header, key);
  const chunkCount = mediaChunkCountV2(size);
  const plain = new Uint8Array(size);
  let plainOffset = 0;
  let streamOffset = SECRETSTREAM_HEADER_BYTES;
  for (let index = 0; index < chunkCount; index++) {
    const finalChunk = index === chunkCount - 1;
    const chunkPlain = finalChunk ? size - plainOffset : FSCP_V2_MEDIA_CHUNK_SIZE;
    const fragmentLength = chunkPlain + SECRETSTREAM_ABYTES;
    const fragment = stream.subarray(streamOffset, streamOffset + fragmentLength);
    const opened = sodium.crypto_secretstream_xchacha20poly1305_pull(state, fragment, null);
    if (!opened) {
      throw new Error("FSCP media v2: фрагмент не прошёл аутентификацию.");
    }
    const expectedTag = finalChunk
      ? sodium.crypto_secretstream_xchacha20poly1305_TAG_FINAL
      : sodium.crypto_secretstream_xchacha20poly1305_TAG_MESSAGE;
    if (opened.tag !== expectedTag) {
      throw new Error(
        finalChunk
          ? "FSCP media v2: последний фрагмент без TAG_FINAL."
          : "FSCP media v2: промежуточный фрагмент без TAG_MESSAGE.",
      );
    }
    if (opened.message.length !== chunkPlain) {
      throw new Error("FSCP media v2: расшифрованный фрагмент неверной длины.");
    }
    plain.set(opened.message, plainOffset);
    plainOffset += chunkPlain;
    streamOffset += fragmentLength;
  }
  if (plainOffset !== size || streamOffset !== stream.length) {
    throw new Error("FSCP media v2: поток не сходится с size.");
  }
  return plain;
}
