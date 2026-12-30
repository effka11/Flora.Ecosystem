import { fromBase64Url, toBase64Url } from "@flora/fscp";

export type AesGcmSubtle = Pick<
  SubtleCrypto,
  "importKey" | "encrypt" | "decrypt"
>;

function toArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

function randomBytes(length: number): Uint8Array {
  const bytes = new Uint8Array(length);
  globalThis.crypto.getRandomValues(bytes);
  return bytes;
}

const SAFE_BLOB_TYPE = /^(?:audio|video|image)\/[a-z0-9][a-z0-9.+-]*$/;

/** Keep decrypted media from becoming an active document (HTML/SVG/XML) in a viewer. */
function safeBlobContentType(value: string): string {
  const base = (value.split(";")[0] ?? "").trim().toLowerCase();
  if (!SAFE_BLOB_TYPE.test(base) || base === "image/svg+xml") return "application/octet-stream";
  return base;
}

export async function encryptAesGcmBlob(
  subtle: AesGcmSubtle,
  blob: Blob,
  contentType = "application/octet-stream",
): Promise<{ encryptedBlob: Blob; keyBase64Url: string; nonceBase64Url: string; contentType: string }> {
  const keyBytes = randomBytes(32);
  const nonce = randomBytes(12);
  const key = await subtle.importKey("raw", toArrayBuffer(keyBytes), "AES-GCM", false, ["encrypt"]);
  const cipher = await subtle.encrypt({ name: "AES-GCM", iv: toArrayBuffer(nonce) }, key, await blob.arrayBuffer());
  return {
    encryptedBlob: new Blob([cipher], { type: "application/octet-stream" }),
    keyBase64Url: toBase64Url(keyBytes),
    nonceBase64Url: toBase64Url(nonce),
    contentType: safeBlobContentType(contentType),
  };
}

export async function decryptAesGcmBlob(
  subtle: AesGcmSubtle,
  params: {
    encryptedBlob: Blob;
    keyBase64Url: string;
    nonceBase64Url: string;
    contentType: string;
  },
): Promise<Blob> {
  const keyBytes = fromBase64Url(params.keyBase64Url);
  const nonce = fromBase64Url(params.nonceBase64Url);
  const key = await subtle.importKey("raw", toArrayBuffer(keyBytes), "AES-GCM", false, ["decrypt"]);
  const plain = await subtle.decrypt(
    { name: "AES-GCM", iv: toArrayBuffer(nonce) },
    key,
    await params.encryptedBlob.arrayBuffer(),
  );
  return new Blob([plain], { type: safeBlobContentType(params.contentType) });
}
