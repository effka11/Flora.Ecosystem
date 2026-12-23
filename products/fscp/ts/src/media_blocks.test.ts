/**
 * §11 media encryption descriptor in the plaintext block model.
 *
 * A v2 stream descriptor must survive normalisation with all six fields; the
 * retired legacy `aes-gcm` shape keeps working; a stream descriptor with a
 * missing or mistyped field is rejected exactly like today's malformed media
 * blocks (not read as media, degraded to the forward-compat `unknown` block).
 */
import { describe, expect, it } from "vitest";
import { normalizeFscpMessagePlaintext, type FscpMessageBlock } from "./envelope.js";

const CLIENT_CREATED_AT = "2026-01-01T00:00:00.000Z";

const STREAM = {
  version: 2,
  algorithm: "xchacha20-poly1305-stream",
  keyBase64Url: "stream-key",
  headerBase64Url: "stream-header",
  chunkSize: 65536,
  size: 4096,
} as const;

function rawPlaintext(blocks: unknown[]): unknown {
  return { type: "blocks", version: 1, blocks, clientCreatedAt: CLIENT_CREATED_AT };
}

function normalizeBlocks(blocks: unknown[]): FscpMessageBlock[] {
  return normalizeFscpMessagePlaintext(rawPlaintext(blocks)).blocks;
}

function imageWith(encryption: unknown): Record<string, unknown> {
  return { kind: "image", assetUuid: "asset-image", contentType: "image/fri", encryption };
}

/** Builds a raw v2 descriptor with arbitrary overrides; key order is irrelevant. */
function streamEncryption(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return { ...STREAM, ...overrides };
}

describe("§11 media stream descriptor (v2)", () => {
  it("v2 image block нормализуется с полным дескриптором", () => {
    const blocks = normalizeBlocks([imageWith(streamEncryption())]);
    expect(blocks).toEqual([
      { kind: "image", assetUuid: "asset-image", contentType: "image/fri", encryption: { ...STREAM } },
    ]);
  });

  it("v2 voice block сохраняет waveform и дескриптор", () => {
    const blocks = normalizeBlocks([
      {
        kind: "voice",
        assetUuid: "asset-voice",
        durationMs: 2100,
        waveform: [0, 0.25, 0.5, 1],
        contentType: "audio/frv",
        encryption: streamEncryption(),
      },
    ]);
    expect(blocks).toEqual([
      {
        kind: "voice",
        assetUuid: "asset-voice",
        durationMs: 2100,
        waveform: [0, 0.25, 0.5, 1],
        contentType: "audio/frv",
        encryption: { ...STREAM },
      },
    ]);
  });

  it("v2 video block сохраняет размеры и дескриптор", () => {
    const blocks = normalizeBlocks([
      {
        kind: "video",
        assetUuid: "asset-video",
        contentType: "video/frcv",
        durationMs: 4200,
        width: 1280,
        height: 720,
        encryption: streamEncryption(),
      },
    ]);
    expect(blocks).toEqual([
      {
        kind: "video",
        assetUuid: "asset-video",
        contentType: "video/frcv",
        durationMs: 4200,
        width: 1280,
        height: 720,
        encryption: { ...STREAM },
      },
    ]);
  });

  it("дескриптор содержит ровно шесть полей: лишние ключи не протекают", () => {
    const blocks = normalizeBlocks([imageWith(streamEncryption({ unexpected: "leak" }))]);
    expect(blocks).toEqual([
      { kind: "image", assetUuid: "asset-image", contentType: "image/fri", encryption: { ...STREAM } },
    ]);
  });

  it("size = 0 — валидная граница", () => {
    const blocks = normalizeBlocks([imageWith(streamEncryption({ size: 0 }))]);
    expect(blocks).toEqual([
      { kind: "image", assetUuid: "asset-image", contentType: "image/fri", encryption: { ...STREAM, size: 0 } },
    ]);
  });
});

describe("legacy aes-gcm descriptor", () => {
  it("legacy блок по-прежнему нормализуется без изменений", () => {
    const legacy = { algorithm: "aes-gcm", keyBase64Url: "legacy-key", nonceBase64Url: "legacy-nonce" };
    const blocks = normalizeBlocks([
      { kind: "image", assetUuid: "asset-image", contentType: "image/png", encryption: legacy },
      {
        kind: "voice",
        assetUuid: "asset-voice",
        durationMs: 1200,
        waveform: [0.5],
        contentType: "audio/ogg",
        encryption: legacy,
      },
    ]);
    expect(blocks).toEqual([
      { kind: "image", assetUuid: "asset-image", contentType: "image/png", encryption: legacy },
      {
        kind: "voice",
        assetUuid: "asset-voice",
        durationMs: 1200,
        waveform: [0.5],
        contentType: "audio/ogg",
        encryption: legacy,
      },
    ]);
  });
});

describe("невалидный stream descriptor отбрасывается как сегодняшний malformed-блок", () => {
  function withoutHeader(): Record<string, unknown> {
    const enc = streamEncryption();
    delete enc.headerBase64Url;
    return enc;
  }

  const cases: Array<[string, Record<string, unknown>]> = [
    ["missing headerBase64Url", withoutHeader()],
    ["wrong version", streamEncryption({ version: 1 })],
    ["wrong algorithm", streamEncryption({ algorithm: "chacha20-poly1305" })],
    ["wrong chunkSize", streamEncryption({ chunkSize: 32768 })],
    ["negative size", streamEncryption({ size: -1 })],
    ["non-integer size", streamEncryption({ size: 1024.5 })],
  ];

  for (const [label, encryption] of cases) {
    it(label, () => {
      // The media block is dropped (the forward-compat placeholder remains,
      // exactly as for any malformed media block today).
      const blocks = normalizeBlocks([imageWith(encryption)]);
      expect(blocks).toEqual([{ kind: "unknown", originalKind: "image" }]);
    });
  }
});

describe("text unaffected", () => {
  it("текстовый plaintext не затронут", () => {
    const out = normalizeFscpMessagePlaintext({ type: "text", body: "привет" });
    expect(out.blocks).toEqual([{ kind: "text", body: "привет" }]);
  });

  it("text и v2 image в одном сообщении сохраняют порядок", () => {
    const blocks = normalizeBlocks([
      { kind: "text", body: "до" },
      imageWith(streamEncryption()),
      { kind: "text", body: "после" },
    ]);
    expect(blocks).toEqual([
      { kind: "text", body: "до" },
      { kind: "image", assetUuid: "asset-image", contentType: "image/fri", encryption: { ...STREAM } },
      { kind: "text", body: "после" },
    ]);
  });
});
