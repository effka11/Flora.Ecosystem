import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";
import type { FscpMediaEncryption } from "./envelope.js";
import {
  FSCP_V2_MEDIA_CHUNK_SIZE,
  openFscpMediaStreamV2,
  sealFscpMediaStreamV2,
  type FscpMediaStreamSealedV2,
} from "./media_v2.js";
import { configureSodiumLoader, type SodiumModule } from "./sodium.js";

const require = createRequire(import.meta.url);
const sodium = require("libsodium-wrappers-sumo") as SodiumModule;

const harnessGoldens = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "..",
  "..",
  "tools",
  "fscp_harness",
  "goldens",
);

type MediaGolden = {
  keyBytesBase64Url: string;
  headerBase64Url: string;
  sizes: { size: number; streamLength: number }[];
  tiny: { plaintextBase64Url: string; streamBase64Url: string; streamLength: number };
};

const mediaGolden = JSON.parse(
  readFileSync(path.join(harnessGoldens, "media_v2.json"), "utf8"),
) as MediaGolden;

beforeAll(async () => {
  await sodium.ready;
  configureSodiumLoader(async () => sodium);
});

const SIZES = [0, 1, 65535, 65536, 65537, 2 * FSCP_V2_MEDIA_CHUNK_SIZE + 3];

const HEADER_BYTES = 24;
const ABYTES = 17;
const URLSAFE_NO_PADDING = sodium.base64_variants.URLSAFE_NO_PADDING;

function plaintext(size: number): Uint8Array {
  const out = new Uint8Array(size);
  for (let index = 0; index < size; index++) {
    out[index] = (index * 31 + 7) & 0xff;
  }
  return out;
}

function expectedStreamLength(size: number): number {
  return HEADER_BYTES + size + ABYTES * Math.max(1, Math.ceil(size / FSCP_V2_MEDIA_CHUNK_SIZE));
}

function descriptorWith(
  sealed: FscpMediaStreamSealedV2,
  patch: Record<string, unknown>,
): FscpMediaEncryption {
  return { ...sealed.encryption, ...patch } as unknown as FscpMediaEncryption;
}

function base64Url(bytes: Uint8Array): string {
  return sodium.to_base64(bytes, URLSAFE_NO_PADDING);
}

describe("FSCP v2 media stream codec", () => {
  it.each(SIZES)("round-trips %i plaintext bytes", async (size) => {
    const source = plaintext(size);
    const sealed = await sealFscpMediaStreamV2(source);
    expect(sealed.stream.length).toBe(expectedStreamLength(size));
    expect(sealed.encryption.size).toBe(size);
    const opened = await openFscpMediaStreamV2(sealed.stream, sealed.encryption);
    expect(opened.length).toBe(size);
    expect(Array.from(opened)).toEqual(Array.from(source));
  });

  it("writes the exact §11 descriptor", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    expect(sealed.encryption).toEqual({
      version: 2,
      algorithm: "xchacha20-poly1305-stream",
      keyBase64Url: sealed.encryption.keyBase64Url,
      headerBase64Url: sealed.encryption.headerBase64Url,
      chunkSize: FSCP_V2_MEDIA_CHUNK_SIZE,
      size: 10,
    });
  });

  it("encodes key and header as unpadded base64url of 32 and 24 bytes", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(3));
    const { keyBase64Url, headerBase64Url } = sealed.encryption;
    for (const value of [keyBase64Url, headerBase64Url]) {
      expect(value).toMatch(/^[A-Za-z0-9_-]+$/);
      expect(value).not.toContain("=");
    }
    expect(keyBase64Url).toHaveLength(43);
    expect(headerBase64Url).toHaveLength(32);
    expect(sodium.from_base64(keyBase64Url, URLSAFE_NO_PADDING)).toHaveLength(32);
    expect(sodium.from_base64(headerBase64Url, URLSAFE_NO_PADDING)).toHaveLength(HEADER_BYTES);
  });

  it("emits one empty TAG_FINAL fragment for empty media", async () => {
    const sealed = await sealFscpMediaStreamV2(new Uint8Array(0));
    expect(sealed.stream.length).toBe(HEADER_BYTES + ABYTES);
    expect(sealed.stream.subarray(0, HEADER_BYTES)).toEqual(
      sodium.from_base64(sealed.encryption.headerBase64Url, URLSAFE_NO_PADDING),
    );
    await expect(openFscpMediaStreamV2(sealed.stream, sealed.encryption)).resolves.toEqual(
      new Uint8Array(0),
    );
  });

  it("rejects a tampered ciphertext byte", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(200));
    const tampered = sealed.stream.slice();
    tampered[HEADER_BYTES + 5] = (tampered[HEADER_BYTES + 5] as number) ^ 0x01;
    await expect(openFscpMediaStreamV2(tampered, sealed.encryption)).rejects.toThrow();
  });

  it("rejects a tampered tag byte in the final fragment", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(200));
    const tampered = sealed.stream.slice();
    tampered[tampered.length - 1] = (tampered[tampered.length - 1] as number) ^ 0x80;
    await expect(openFscpMediaStreamV2(tampered, sealed.encryption)).rejects.toThrow();
  });

  it("rejects a stream header that differs from the descriptor", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(64));
    const tampered = sealed.stream.slice();
    tampered[0] = (tampered[0] as number) ^ 0x01;
    await expect(openFscpMediaStreamV2(tampered, sealed.encryption)).rejects.toThrow();
  });

  it("rejects a foreign key", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(100));
    const other = await sealFscpMediaStreamV2(plaintext(100));
    await expect(
      openFscpMediaStreamV2(
        sealed.stream,
        descriptorWith(sealed, { keyBase64Url: other.encryption.keyBase64Url }),
      ),
    ).rejects.toThrow();
  });

  it("rejects a foreign header", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(100));
    const other = await sealFscpMediaStreamV2(plaintext(100));
    await expect(
      openFscpMediaStreamV2(
        sealed.stream,
        descriptorWith(sealed, { headerBase64Url: other.encryption.headerBase64Url }),
      ),
    ).rejects.toThrow();
  });

  it("rejects a truncated stream", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(FSCP_V2_MEDIA_CHUNK_SIZE + 10));
    await expect(
      openFscpMediaStreamV2(sealed.stream.subarray(0, sealed.stream.length - 1), sealed.encryption),
    ).rejects.toThrow();
  });

  it("rejects a stream with trailing bytes", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(100));
    const longer = new Uint8Array(sealed.stream.length + 1);
    longer.set(sealed.stream);
    await expect(openFscpMediaStreamV2(longer, sealed.encryption)).rejects.toThrow();
  });

  it("requires the final fragment to carry TAG_FINAL", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(FSCP_V2_MEDIA_CHUNK_SIZE + 100));
    const firstFragmentOnly = sealed.stream.subarray(
      0,
      HEADER_BYTES + FSCP_V2_MEDIA_CHUNK_SIZE + ABYTES,
    );
    await expect(
      openFscpMediaStreamV2(firstFragmentOnly, descriptorWith(sealed, { size: FSCP_V2_MEDIA_CHUNK_SIZE })),
    ).rejects.toThrow(/TAG_FINAL/);
  });

  it("rejects a wrong chunkSize", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    await expect(
      openFscpMediaStreamV2(sealed.stream, descriptorWith(sealed, { chunkSize: 32768 })),
    ).rejects.toThrow(/chunkSize/);
  });

  it("rejects a wrong algorithm", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    await expect(
      openFscpMediaStreamV2(sealed.stream, descriptorWith(sealed, { algorithm: "aes-gcm" })),
    ).rejects.toThrow(/algorithm/);
  });

  it("rejects a legacy v1 descriptor", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    const legacy = {
      algorithm: "aes-gcm",
      keyBase64Url: sealed.encryption.keyBase64Url,
      nonceBase64Url: sealed.encryption.headerBase64Url,
    } as unknown as FscpMediaEncryption;
    await expect(openFscpMediaStreamV2(sealed.stream, legacy)).rejects.toThrow();
  });

  it("rejects a wrong version", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    await expect(
      openFscpMediaStreamV2(sealed.stream, descriptorWith(sealed, { version: 1 })),
    ).rejects.toThrow(/version/);
  });

  it("rejects a size that does not match the stream", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(100));
    for (const size of [99, 101, 0]) {
      await expect(
        openFscpMediaStreamV2(sealed.stream, descriptorWith(sealed, { size })),
      ).rejects.toThrow(/длина потока/);
    }
  });

  it("rejects a non-integer or negative size", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    for (const size of [1.5, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      await expect(
        openFscpMediaStreamV2(sealed.stream, descriptorWith(sealed, { size })),
      ).rejects.toThrow(/size/);
    }
  });

  it("rejects a key or header of the wrong length", async () => {
    const sealed = await sealFscpMediaStreamV2(plaintext(10));
    await expect(
      openFscpMediaStreamV2(
        sealed.stream,
        descriptorWith(sealed, { keyBase64Url: base64Url(new Uint8Array(31)) }),
      ),
    ).rejects.toThrow(/keyBase64Url/);
    await expect(
      openFscpMediaStreamV2(
        sealed.stream,
        descriptorWith(sealed, { headerBase64Url: base64Url(new Uint8Array(23)) }),
      ),
    ).rejects.toThrow(/headerBase64Url/);
  });
});

describe("golden: tools/fscp_harness/goldens/media_v2.json", () => {
  function goldenEncryption(size: number): FscpMediaEncryption {
    return {
      version: 2,
      algorithm: "xchacha20-poly1305-stream",
      keyBase64Url: mediaGolden.keyBytesBase64Url,
      headerBase64Url: mediaGolden.headerBase64Url,
      chunkSize: FSCP_V2_MEDIA_CHUNK_SIZE,
      size,
    };
  }

  it("opens the harness-produced single-chunk stream", async () => {
    const stream = sodium.from_base64(mediaGolden.tiny.streamBase64Url, URLSAFE_NO_PADDING);
    const expected = sodium.from_base64(mediaGolden.tiny.plaintextBase64Url, URLSAFE_NO_PADDING);
    expect(stream).toHaveLength(mediaGolden.tiny.streamLength);
    expect(stream.subarray(0, HEADER_BYTES)).toEqual(
      sodium.from_base64(mediaGolden.headerBase64Url, URLSAFE_NO_PADDING),
    );
    await expect(openFscpMediaStreamV2(stream, goldenEncryption(expected.length))).resolves.toEqual(
      expected,
    );
  });

  it("matches the golden stream-length table", async () => {
    for (const entry of mediaGolden.sizes) {
      const sealed = await sealFscpMediaStreamV2(plaintext(entry.size));
      expect(sealed.stream.length).toBe(entry.streamLength);
      expect(sealed.stream.length).toBe(expectedStreamLength(entry.size));
      await expect(openFscpMediaStreamV2(sealed.stream, sealed.encryption)).resolves.toHaveLength(
        entry.size,
      );
    }
  });
});
