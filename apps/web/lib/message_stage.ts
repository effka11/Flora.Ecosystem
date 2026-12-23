import type {
  FscpImageBlock,
  FscpMessageBlock,
  FscpVideoBlock,
  FscpVoiceBlock,
} from "@/lib/fscp/facade";
import { MAX_MESSAGE_IMAGES } from "@/lib/message_images";
import { MAX_MESSAGE_VIDEOS } from "@/lib/message_videos";

/** Voice clips staged in one outgoing message. */
export const MAX_STAGED_VOICES = 4;

export type StagedMediaKind = "image" | "video" | "voice";

export type StagedMediaCounts = {
  images: number;
  videos: number;
  voices: number;
};

export type StagedMediaRef = {
  kind: StagedMediaKind;
  /** Index inside the kind-specific stage array. */
  index: number;
};

export type StagedItemLike = {
  id: string;
};

export type StagedItems = {
  images: readonly StagedItemLike[];
  videos: readonly StagedItemLike[];
  voices: readonly StagedItemLike[];
};

export function stagedMediaTotal(counts: StagedMediaCounts): number {
  return counts.images + counts.videos + counts.voices;
}

export function formatMediaDuration(durationMs: number): string {
  const total = Math.max(0, Math.floor(durationMs / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${seconds.toString().padStart(2, "0")}`;
}

export function formatMediaSize(sizeBytes: number): string {
  const bytes = Math.max(0, Math.round(sizeBytes));
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} МБ`;
  }
  return `${Math.max(1, Math.round(bytes / 1024))} КБ`;
}

export function stagedMediaKindLabel(kind: StagedMediaKind): string {
  switch (kind) {
    case "image":
      return "Фото";
    case "video":
      return "Видео";
    case "voice":
      return "Голосовое";
  }
}

function stagedCountLabel(kind: StagedMediaKind, count: number): string {
  if (kind === "image") return `${count} фото`;
  if (kind === "video") return `${count} видео`;
  const mod10 = count % 10;
  const mod100 = count % 100;
  return `${count} ${mod10 === 1 && mod100 !== 11 ? "голосовое" : "голосовых"}`;
}

export function stagedMediaSummary(counts: StagedMediaCounts): string {
  const parts: string[] = [];
  if (counts.images > 0) parts.push(stagedCountLabel("image", counts.images));
  if (counts.videos > 0) parts.push(stagedCountLabel("video", counts.videos));
  if (counts.voices > 0) parts.push(stagedCountLabel("voice", counts.voices));
  return parts.join(" · ");
}

export function stagedMediaMetaLabel(
  kind: StagedMediaKind,
  meta: { durationMs?: number; sizeBytes?: number } = {},
): string {
  const parts = [stagedMediaKindLabel(kind)];
  if (kind !== "image" && meta.durationMs !== undefined) {
    parts.push(formatMediaDuration(meta.durationMs));
  }
  if (meta.sizeBytes !== undefined) {
    parts.push(formatMediaSize(meta.sizeBytes));
  }
  return parts.join(" · ");
}

export function stagedMediaStagingOrder(items: StagedItems): StagedMediaRef[] {
  const refs: StagedMediaRef[] = [];
  items.images.forEach((_, index) => refs.push({ kind: "image", index }));
  items.videos.forEach((_, index) => refs.push({ kind: "video", index }));
  items.voices.forEach((_, index) => refs.push({ kind: "voice", index }));
  return refs;
}

export function stagedMediaRefAt(items: StagedItems, ordinal: number): StagedMediaRef | null {
  if (!Number.isInteger(ordinal) || ordinal < 0) return null;
  return stagedMediaStagingOrder(items)[ordinal] ?? null;
}

/** Position of a staged item in the flat stage order (photos, videos, voices). */
export function stagedMediaOrdinal(counts: StagedMediaCounts, ref: StagedMediaRef): number {
  if (ref.kind === "image") return ref.index;
  if (ref.kind === "video") return counts.images + ref.index;
  return counts.images + counts.videos + ref.index;
}

export function stagedMediaOverflowMessage(kind: StagedMediaKind, counts: StagedMediaCounts): string | null {
  if (kind === "image" && counts.images >= MAX_MESSAGE_IMAGES) {
    return `Не более ${MAX_MESSAGE_IMAGES} фото в одном сообщении.`;
  }
  if (kind === "video" && counts.videos >= MAX_MESSAGE_VIDEOS) {
    return `Не более ${MAX_MESSAGE_VIDEOS} видео в одном сообщении.`;
  }
  if (kind === "voice" && counts.voices >= MAX_STAGED_VOICES) {
    return `Не более ${MAX_STAGED_VOICES} голосовых в одном сообщении.`;
  }
  return null;
}

export function hasStagedSendContent(state: {
  text: string;
  counts: StagedMediaCounts;
}): boolean {
  return state.text.trim().length > 0 || stagedMediaTotal(state.counts) > 0;
}

export function isStagedSendBlocked(state: {
  sending: boolean;
  recording: boolean;
  mediaPreparing: boolean;
}): boolean {
  return state.sending || state.recording || state.mediaPreparing;
}

/**
 * Block order is the visible stage order: text, then photos, videos and voices.
 * The frozen FSCP v1 plaintext already carries any number of image/video/voice blocks.
 */
export function buildOutgoingMessageBlocks(input: {
  text: string;
  images: readonly FscpImageBlock[];
  videos: readonly FscpVideoBlock[];
  voices: readonly FscpVoiceBlock[];
}): FscpMessageBlock[] {
  const blocks: FscpMessageBlock[] = [];
  const body = input.text.trim();
  if (body.length > 0) blocks.push({ kind: "text", body });
  blocks.push(...input.images, ...input.videos, ...input.voices);
  return blocks;
}
