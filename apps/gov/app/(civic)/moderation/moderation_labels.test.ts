import assert from "node:assert/strict";
import test from "node:test";
import { labelFrankingReviewedBlock, labelFrankingVerification } from "./moderation_labels";

test("reviewed text block is the message body, not a crypto dump", () => {
  assert.equal(labelFrankingReviewedBlock({ kind: "text", body: "wqqeqwe" }), "wqqeqwe");
  assert.equal(
    labelFrankingReviewedBlock({
      kind: "image",
      assetUuid: "a",
      contentType: "image/jpeg",
      encryption: { algorithm: "aes-gcm", keyBase64Url: "k", nonceBase64Url: "n" },
    }),
    "Фото",
  );
  assert.equal(
    labelFrankingReviewedBlock({
      kind: "video",
      assetUuid: "b",
      contentType: "video/mp4",
      durationMs: 1000,
      width: 640,
      height: 360,
      encryption: {
        version: 2,
        algorithm: "xchacha20-poly1305-stream",
        keyBase64Url: "k",
        headerBase64Url: "h",
        chunkSize: 65536,
        size: 1024,
      },
    }),
    "Видео",
  );
});

test("verification label stays human-readable", () => {
  assert.equal(labelFrankingVerification("unverifiable"), "Неверифицируемая");
  assert.equal(labelFrankingVerification("verifiable"), "Верифицируемая");
});
