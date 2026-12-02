import assert from "node:assert/strict";
import test from "node:test";
import type { FscpImageBlock, FscpVideoBlock, FscpVoiceBlock } from "./fscp/facade";
import { MAX_MESSAGE_IMAGES, mergeMessageImageFiles } from "./message_images";
import { MAX_MESSAGE_VIDEOS } from "./message_videos";
import {
  MAX_STAGED_VOICES,
  buildOutgoingMessageBlocks,
  formatMediaDuration,
  formatMediaSize,
  hasStagedSendContent,
  isStagedSendBlocked,
  stagedMediaMetaLabel,
  stagedMediaOrdinal,
  stagedMediaOverflowMessage,
  stagedMediaRefAt,
  stagedMediaStagingOrder,
  stagedMediaSummary,
} from "./message_stage";

function file(name: string, type: string, bytes = 8): File {
  return new File([new Uint8Array(bytes)], name, { type });
}

function imageBlock(assetUuid: string): FscpImageBlock {
  return {
    kind: "image",
    assetUuid,
    contentType: "image/jpeg",
    encryption: { algorithm: "aes-gcm", keyBase64Url: "key", nonceBase64Url: "nonce" },
  };
}

function videoBlock(assetUuid: string): FscpVideoBlock {
  return {
    kind: "video",
    assetUuid,
    contentType: "video/webm",
    durationMs: 4_000,
    width: 640,
    height: 360,
    encryption: { algorithm: "aes-gcm", keyBase64Url: "key", nonceBase64Url: "nonce" },
  };
}

function voiceBlock(assetUuid: string): FscpVoiceBlock {
  return {
    kind: "voice",
    assetUuid,
    durationMs: 1_500,
    waveform: [0.2, 0.8, 0.4],
    contentType: "audio/webm",
    encryption: { algorithm: "aes-gcm", keyBase64Url: "key", nonceBase64Url: "nonce" },
  };
}

test("photo stage accepts more than four items and keeps selection order", () => {
  assert.ok(MAX_MESSAGE_IMAGES > 4);
  const picked = Array.from({ length: 5 }, (_, index) => file(`photo-${index}.png`, "image/png"));
  const result = mergeMessageImageFiles([], picked);
  assert.equal(result.added, 5);
  assert.equal(result.skippedLimit, 0);
  assert.deepEqual(
    result.next.map((item) => item.name),
    picked.map((item) => item.name),
  );
});

test("staged media keeps a stable order across mixed kinds", () => {
  const items = {
    images: [{ id: "i0" }, { id: "i1" }],
    videos: [{ id: "v0" }, { id: "v1" }],
    voices: [{ id: "a0" }, { id: "a1" }],
  };
  assert.deepEqual(stagedMediaStagingOrder(items), [
    { kind: "image", index: 0 },
    { kind: "image", index: 1 },
    { kind: "video", index: 0 },
    { kind: "video", index: 1 },
    { kind: "voice", index: 0 },
    { kind: "voice", index: 1 },
  ]);
  assert.deepEqual(stagedMediaRefAt(items, 3), { kind: "video", index: 1 });
  assert.deepEqual(stagedMediaRefAt(items, 4), { kind: "voice", index: 0 });
  assert.equal(stagedMediaRefAt(items, 6), null);
});

test("removal ordinal maps to the flat stage slot used for focus return", () => {
  const counts = { images: 5, videos: 2, voices: 2 };
  assert.equal(stagedMediaOrdinal(counts, { kind: "image", index: 4 }), 4);
  assert.equal(stagedMediaOrdinal(counts, { kind: "video", index: 1 }), 6);
  assert.equal(stagedMediaOrdinal(counts, { kind: "voice", index: 1 }), 8);
});

test("five photos, two videos and two voices form one message with nine media blocks", () => {
  const blocks = buildOutgoingMessageBlocks({
    text: "",
    images: Array.from({ length: 5 }, (_, index) => imageBlock(`i${index}`)),
    videos: [videoBlock("v0"), videoBlock("v1")],
    voices: [voiceBlock("a0"), voiceBlock("a1")],
  });
  assert.equal(blocks.length, 9);
  assert.deepEqual(
    blocks.map((block) => block.kind),
    ["image", "image", "image", "image", "image", "video", "video", "voice", "voice"],
  );
});

test("outgoing blocks are text, photos, videos and voices in stage order", () => {
  const blocks = buildOutgoingMessageBlocks({
    text: "  caption  ",
    images: [imageBlock("i0"), imageBlock("i1")],
    videos: [videoBlock("v0"), videoBlock("v1")],
    voices: [voiceBlock("a0"), voiceBlock("a1")],
  });
  assert.deepEqual(
    blocks.map((block) => block.kind),
    ["text", "image", "image", "video", "video", "voice", "voice"],
  );
  assert.equal(blocks[0]?.kind === "text" ? blocks[0].body : null, "caption");
});

test("empty text is not sent as an empty block", () => {
  const blocks = buildOutgoingMessageBlocks({
    text: "   ",
    images: [imageBlock("i0")],
    videos: [],
    voices: [],
  });
  assert.deepEqual(blocks.map((block) => block.kind), ["image"]);
});

test("send content includes staged voices; preparing blocks the send", () => {
  const counts = { images: 0, videos: 2, voices: 2 };
  assert.equal(hasStagedSendContent({ text: "", counts }), true);
  assert.equal(hasStagedSendContent({ text: "  ", counts: { images: 0, videos: 0, voices: 0 } }), false);
  assert.equal(
    isStagedSendBlocked({ sending: false, recording: false, mediaPreparing: false }),
    false,
  );
  assert.equal(isStagedSendBlocked({ sending: false, recording: false, mediaPreparing: true }), true);
  assert.equal(isStagedSendBlocked({ sending: true, recording: false, mediaPreparing: false }), true);
  assert.equal(isStagedSendBlocked({ sending: false, recording: true, mediaPreparing: false }), true);
});

test("stage caps report one message per kind beyond the limit", () => {
  assert.ok(MAX_MESSAGE_VIDEOS > 1);
  assert.ok(MAX_STAGED_VOICES > 1);
  assert.equal(
    stagedMediaOverflowMessage("image", { images: MAX_MESSAGE_IMAGES, videos: 0, voices: 0 }),
    `Не более ${MAX_MESSAGE_IMAGES} фото в одном сообщении.`,
  );
  assert.equal(
    stagedMediaOverflowMessage("video", { images: 0, videos: MAX_MESSAGE_VIDEOS, voices: 0 }),
    `Не более ${MAX_MESSAGE_VIDEOS} видео в одном сообщении.`,
  );
  assert.equal(
    stagedMediaOverflowMessage("voice", { images: 0, videos: 0, voices: MAX_STAGED_VOICES }),
    `Не более ${MAX_STAGED_VOICES} голосовых в одном сообщении.`,
  );
  assert.equal(stagedMediaOverflowMessage("image", { images: 1, videos: 0, voices: 0 }), null);
});

test("stage labels show kind, duration and size without em dashes", () => {
  assert.equal(formatMediaDuration(0), "0:00");
  assert.equal(formatMediaDuration(65_000), "1:05");
  assert.equal(formatMediaSize(512), "1 КБ");
  assert.equal(formatMediaSize(1_500_000), "1,4 МБ");
  assert.equal(
    stagedMediaMetaLabel("video", { durationMs: 65_000, sizeBytes: 1_500_000 }),
    "Видео · 1:05 · 1,4 МБ",
  );
  assert.equal(stagedMediaMetaLabel("image", { sizeBytes: 512 }), "Фото · 1 КБ");
  assert.equal(
    stagedMediaMetaLabel("voice", { durationMs: 2_000, sizeBytes: 512 }),
    "Голосовое · 0:02 · 1 КБ",
  );
  assert.equal(stagedMediaSummary({ images: 2, videos: 1, voices: 1 }), "2 фото · 1 видео · 1 голосовое");
  assert.equal(stagedMediaSummary({ images: 0, videos: 0, voices: 2 }), "2 голосовых");
  const labels = [
    stagedMediaMetaLabel("image", { sizeBytes: 512 }),
    stagedMediaMetaLabel("video", { durationMs: 1_000, sizeBytes: 512 }),
    stagedMediaMetaLabel("voice", { durationMs: 1_000, sizeBytes: 512 }),
    stagedMediaSummary({ images: 2, videos: 1, voices: 1 }),
  ];
  assert.ok(labels.every((label) => !label.includes("\u2014")));
});
