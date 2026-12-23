import { decryptVoiceBlob } from "@/app/(dashboard)/messages/voice_crypto";
import type {
  FscpImageBlock,
  FscpMessagePlaintext,
  FscpVideoBlock,
  FscpVoiceBlock,
} from "@/lib/fscp/facade";
import { openFscpMediaStreamV2, ensureFscpSodium, type FscpMediaEncryption } from "@/lib/fscp/facade";
import {
  apiDownloadMessageImageAsset,
  apiDownloadMessageVideoAsset,
  apiDownloadMessageVoiceAsset,
} from "@/lib/social_api";
import { acceptsFrcI } from "@flora/client-core/frc_i";

function assertFriImage(block: FscpImageBlock): void {
  if (!acceptsFrcI(block.contentType)) {
    throw new Error("Сообщение содержит не-FRI изображение (legacy больше не поддерживается).");
  }
}

const TTL_MS = 300_000;
const MAX_IDLE_PRELOAD_ASSETS = 16;
/** Session-wide object URLs. Evicting one revokes its blob URL. */
export const MESSAGE_MEDIA_CACHE_LIMIT = 64;

type EncryptedMediaBlock = {
  assetUuid: string;
  contentType: string;
  encryption: FscpMediaEncryption;
};

type CachedMedia = {
  blob: Blob;
  objectUrl: string;
  fetchedAt: number;
};

const cache = new Map<string, CachedMedia>();
const inflight = new Map<string, Promise<string>>();

function normalizeAssetId(assetUuid: string): string {
  return assetUuid.trim().toLowerCase();
}

function isFresh(entry: CachedMedia): boolean {
  return Date.now() - entry.fetchedAt < TTL_MS;
}

function evictMediaOverflow(keepId: string): void {
  while (cache.size > MESSAGE_MEDIA_CACHE_LIMIT) {
    let oldest: string | undefined;
    for (const key of cache.keys()) {
      if (key === keepId) continue;
      oldest = key;
      break;
    }
    if (!oldest) break;
    const evicted = cache.get(oldest);
    if (evicted) URL.revokeObjectURL(evicted.objectUrl);
    cache.delete(oldest);
  }
}

function storeBlob(assetUuid: string, blob: Blob): string {
  const id = normalizeAssetId(assetUuid);
  const existing = cache.get(id);
  if (existing && isFresh(existing)) {
    cache.delete(id);
    cache.set(id, existing);
    return existing.objectUrl;
  }
  if (existing) URL.revokeObjectURL(existing.objectUrl);
  const objectUrl = URL.createObjectURL(blob);
  cache.delete(id);
  cache.set(id, { blob, objectUrl, fetchedAt: Date.now() });
  evictMediaOverflow(id);
  return objectUrl;
}

export function cacheDecryptedMessageMedia(assetUuid: string, blob: Blob): string {
  return storeBlob(assetUuid, blob);
}

/**
 * Registers plaintext blobs of a message the sender just uploaded. `assetUuids` and `blobs` are
 * positional pairs; a length mismatch registers nothing so a partial list cannot shadow the wire.
 */
export function cacheSentMessageMediaAssets(
  assetUuids: readonly string[],
  blobs: readonly Blob[],
): void {
  if (assetUuids.length !== blobs.length) return;
  for (let index = 0; index < assetUuids.length; index += 1) {
    const assetUuid = assetUuids[index];
    const blob = blobs[index];
    if (!assetUuid || assetUuid.trim().length === 0) continue;
    if (!blob || blob.size === 0) continue;
    storeBlob(assetUuid, blob);
  }
}

export function messageMediaCacheSize(): number {
  return cache.size;
}

export function messageMediaObjectUrls(): string[] {
  return [...cache.values()].map((entry) => entry.objectUrl);
}

export function clearAllMessageMedia(): void {
  for (const entry of cache.values()) URL.revokeObjectURL(entry.objectUrl);
  cache.clear();
  inflight.clear();
}

async function downloadAndDecrypt(
  block: EncryptedMediaBlock,
  download: (assetUuid: string) => Promise<Blob>,
): Promise<Blob> {
  const encryptedBlob = await download(block.assetUuid);
  const encryption = block.encryption;
  if (encryption.algorithm === "aes-gcm") {
    return decryptVoiceBlob({
      encryptedBlob,
      keyBase64Url: encryption.keyBase64Url,
      nonceBase64Url: encryption.nonceBase64Url,
      contentType: block.contentType,
    });
  }
  const stream = new Uint8Array(await encryptedBlob.arrayBuffer());
  await ensureFscpSodium();
  const plain = await openFscpMediaStreamV2(stream, encryption);
  // Copy into a fresh ArrayBuffer-backed view: BlobPart rejects a possibly shared buffer.
  return new Blob([new Uint8Array(plain)], { type: block.contentType });
}

async function ensureObjectUrl(
  block: EncryptedMediaBlock,
  download: (assetUuid: string) => Promise<Blob>,
): Promise<string> {
  const cached = peekMessageMediaObjectUrl(block.assetUuid);
  if (cached) return cached;
  const id = normalizeAssetId(block.assetUuid);
  const pending = inflight.get(id);
  if (pending) return pending;
  const task = downloadAndDecrypt(block, download)
    .then((blob) => storeBlob(block.assetUuid, blob))
    .finally(() => {
      inflight.delete(id);
    });
  inflight.set(id, task);
  return task;
}

export function peekMessageMediaObjectUrl(assetUuid: string): string | null {
  const id = normalizeAssetId(assetUuid);
  const entry = cache.get(id);
  if (!entry || !isFresh(entry)) return null;
  return entry.objectUrl;
}

export function peekMessageMediaBlob(assetUuid: string): Blob | null {
  const id = normalizeAssetId(assetUuid);
  const entry = cache.get(id);
  if (!entry || !isFresh(entry)) return null;
  return entry.blob;
}

export function ensureMessageImageObjectUrl(block: FscpImageBlock): Promise<string> {
  const cached = peekMessageMediaObjectUrl(block.assetUuid);
  if (cached) return Promise.resolve(cached);
  const id = normalizeAssetId(block.assetUuid);
  const existing = inflight.get(id);
  if (existing) return existing;
  const task = (async () => {
    assertFriImage(block);
    // Store FRI bytes as-is; FrcImage decodes to ImageBitmap without a PNG detour.
    return downloadAndDecrypt(block, apiDownloadMessageImageAsset);
  })()
    .then((blob) => storeBlob(block.assetUuid, blob))
    .finally(() => inflight.delete(id));
  inflight.set(id, task);
  return task;
}

export function ensureMessageVideoObjectUrl(block: FscpVideoBlock): Promise<string> {
  return ensureObjectUrl(block, apiDownloadMessageVideoAsset);
}

export function ensureMessageVoiceObjectUrl(block: FscpVoiceBlock): Promise<string> {
  return ensureObjectUrl(block, apiDownloadMessageVoiceAsset);
}

function preloadBlock(block: EncryptedMediaBlock, download: (assetUuid: string) => Promise<Blob>): void {
  const id = normalizeAssetId(block.assetUuid);
  if (peekMessageMediaObjectUrl(block.assetUuid) || inflight.has(id)) return;
  void ensureObjectUrl(block, download).catch(() => {});
}

export function preloadMessageImage(block: FscpImageBlock): void {
  void ensureMessageImageObjectUrl(block).catch(() => {});
}

export function preloadMessageVideo(block: FscpVideoBlock): void {
  preloadBlock(block, apiDownloadMessageVideoAsset);
}

export function preloadMessageVoice(block: FscpVoiceBlock): void {
  preloadBlock(block, apiDownloadMessageVoiceAsset);
}

export function preloadMessageMediaFromPlaintexts(
  plaintexts: FscpMessagePlaintext[],
  maxAssets = MAX_IDLE_PRELOAD_ASSETS,
): void {
  let count = 0;
  for (const plain of plaintexts) {
    for (const block of plain.blocks) {
      if (count >= maxAssets) return;
      if (block.kind === "image") {
        preloadMessageImage(block);
        count++;
      } else       if (block.kind === "video") {
        preloadMessageVideo(block);
        count++;
      } else if (block.kind === "voice") {
        preloadMessageVoice(block);
        count++;
      }
    }
  }
}

export function invalidateMessageMediaAsset(assetUuid: string): void {
  const id = normalizeAssetId(assetUuid);
  const entry = cache.get(id);
  if (entry) URL.revokeObjectURL(entry.objectUrl);
  cache.delete(id);
  inflight.delete(id);
}
