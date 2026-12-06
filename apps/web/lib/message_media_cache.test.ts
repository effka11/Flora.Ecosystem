import assert from "node:assert/strict";
import test, { beforeEach } from "node:test";
import {
  cacheSentMessageMediaAssets,
  clearAllMessageMedia,
  messageMediaCacheSize,
  peekMessageMediaObjectUrl,
} from "./message_media_cache";

// The module calls the browser object-URL API, which Node does not provide for `Blob`.
const realCreateObjectUrl = URL.createObjectURL;
const realRevokeObjectUrl = URL.revokeObjectURL;

function setUrlMethod(name: "createObjectURL" | "revokeObjectURL", value: unknown): void {
  Object.defineProperty(URL, name, { configurable: true, writable: true, value });
}

type UrlDoubles = {
  readonly revoked: string[];
  readonly restore: () => void;
};

function installUrlDoubles(): UrlDoubles {
  const revoked: string[] = [];
  let created = 0;
  setUrlMethod("createObjectURL", () => {
    created += 1;
    return `blob:test-sent-media-${created}`;
  });
  setUrlMethod("revokeObjectURL", (url: string) => {
    revoked.push(url);
  });
  return {
    revoked,
    restore: () => {
      setUrlMethod("createObjectURL", realCreateObjectUrl);
      setUrlMethod("revokeObjectURL", realRevokeObjectUrl);
    },
  };
}

beforeEach(() => {
  clearAllMessageMedia();
});

test("registers positional pairs in order and normalizes ids like the cache", () => {
  const doubles = installUrlDoubles();
  try {
    cacheSentMessageMediaAssets(
      ["asset-b", " ASSET-A  ", "asset-C"],
      [new Blob(["b"]), new Blob(["a"]), new Blob(["c"])],
    );

    assert.equal(messageMediaCacheSize(), 3);
    assert.equal(peekMessageMediaObjectUrl("asset-b"), "blob:test-sent-media-1");
    assert.equal(peekMessageMediaObjectUrl(" asset-a "), "blob:test-sent-media-2");
    assert.equal(peekMessageMediaObjectUrl("ASSET-C"), "blob:test-sent-media-3");
    assert.deepEqual(doubles.revoked, []);
  } finally {
    clearAllMessageMedia();
    doubles.restore();
  }
});

test("a length mismatch registers nothing", () => {
  const doubles = installUrlDoubles();
  try {
    cacheSentMessageMediaAssets(["asset-1", "asset-2"], [new Blob(["x"])]);
    assert.equal(messageMediaCacheSize(), 0);
    assert.equal(peekMessageMediaObjectUrl("asset-1"), null);
    assert.equal(peekMessageMediaObjectUrl("asset-2"), null);

    cacheSentMessageMediaAssets(["asset-1"], [new Blob(["x"]), new Blob(["y"])]);
    assert.equal(messageMediaCacheSize(), 0);
    assert.equal(peekMessageMediaObjectUrl("asset-1"), null);
  } finally {
    clearAllMessageMedia();
    doubles.restore();
  }
});

test("skips a blank id and an empty blob while registering the valid pair", () => {
  const doubles = installUrlDoubles();
  try {
    cacheSentMessageMediaAssets(
      ["asset-ok", "   ", "asset-empty"],
      [new Blob(["ok"]), new Blob(["ignored"]), new Blob([])],
    );

    assert.equal(messageMediaCacheSize(), 1);
    assert.equal(peekMessageMediaObjectUrl("asset-ok"), "blob:test-sent-media-1");
    assert.equal(peekMessageMediaObjectUrl("   "), null);
    assert.equal(peekMessageMediaObjectUrl("asset-empty"), null);
    assert.deepEqual(doubles.revoked, []);
  } finally {
    clearAllMessageMedia();
    doubles.restore();
  }
});

test("clearAllMessageMedia revokes every object url and empties the cache", () => {
  const doubles = installUrlDoubles();
  try {
    cacheSentMessageMediaAssets(
      ["asset-a", "asset-b"],
      [new Blob(["a"]), new Blob(["b"])],
    );
    assert.equal(messageMediaCacheSize(), 2);

    clearAllMessageMedia();

    assert.equal(messageMediaCacheSize(), 0);
    assert.equal(peekMessageMediaObjectUrl("asset-a"), null);
    assert.equal(peekMessageMediaObjectUrl("asset-b"), null);
    assert.deepEqual(doubles.revoked, ["blob:test-sent-media-1", "blob:test-sent-media-2"]);
  } finally {
    clearAllMessageMedia();
    doubles.restore();
  }
});
