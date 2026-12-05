import assert from "node:assert/strict";
import test from "node:test";
import type { FscpMediaStreamEncryptionV2 } from "@flora/client-core/fscp";
import { ApiRequestError } from "@/lib/authorized_fetch";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api.js";
import {
  uploadMessageMediaV2,
  type UploadMessageMediaV2Params,
} from "./messaging_media_v2_api.js";

const ASSET = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const TO_USER = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

const ENCRYPTION: FscpMediaStreamEncryptionV2 = {
  version: 2,
  algorithm: "xchacha20-poly1305-stream",
  keyBase64Url: "ZmFrZS1rZXk",
  headerBase64Url: "ZmFrZS1oZWFkZXI",
  chunkSize: 65536,
  size: 130000,
};

const FILE_BYTES = new Uint8Array([7, 8, 9, 10, 11]);
const SOURCE_BLOB = new Blob([FILE_BYTES], { type: "video/mp4" });

const PARAMS: UploadMessageMediaV2Params = {
  kind: "video",
  toUserUuid: TO_USER,
  encryption: ENCRYPTION,
  durationMs: 4200,
  contentType: "video/mp4",
  file: SOURCE_BLOB,
};

type RecordedCall = Readonly<{
  path: string;
  method: string | undefined;
  headers: Record<string, string>;
  body: unknown;
}>;

function readHeaders(init: RequestInit | undefined): Record<string, string> {
  const headers = init?.headers;
  if (!headers) return {};
  if (headers instanceof Headers) {
    const out: Record<string, string> = {};
    headers.forEach((value, name) => {
      out[name.toLowerCase()] = value;
    });
    return out;
  }
  if (Array.isArray(headers)) {
    return Object.fromEntries(headers.map(([name, value]) => [name.toLowerCase(), value]));
  }
  return Object.fromEntries(
    Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]),
  );
}

function recordingFetch(respond: (call: RecordedCall) => Response | Promise<Response>): {
  fetchImpl: E2eV2Fetch;
  calls: RecordedCall[];
} {
  const calls: RecordedCall[] = [];
  const fetchImpl: E2eV2Fetch = async (path, init) => {
    const call: RecordedCall = {
      path,
      method: init?.method,
      headers: readHeaders(init),
      body: init?.body ?? null,
    };
    calls.push(call);
    return respond(call);
  };
  return { fetchImpl, calls };
}

function jsonResponse(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

function validUploadResponse(): unknown {
  return {
    mediaAssetUuid: ASSET,
    kind: "video",
    size: 130000,
    streamLength: 130101,
  };
}

function readForm(call: RecordedCall | undefined): FormData {
  assert.ok(call, "expected one fetch call");
  assert.ok(call.body instanceof FormData, "expected a FormData body");
  return call.body;
}

async function expectPlainError(run: () => Promise<unknown>, label: string): Promise<void> {
  await assert.rejects(run, (error: unknown) => {
    assert.ok(error instanceof Error, `${label}: expected an Error`);
    assert.equal(
      error instanceof ApiRequestError,
      false,
      `${label}: validation failures must not be ApiRequestError`,
    );
    return true;
  });
}

// ── request shape ────────────────────────────────────────────────────────────

test("uploadMessageMediaV2 posts multipart to the media-assets route", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validUploadResponse()));

  await uploadMessageMediaV2(PARAMS, fetchImpl);

  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.path, "/api/messaging/media-assets");
  assert.equal(calls[0]?.method, "POST");
  assert.deepEqual(calls[0]?.headers, {});
});

test("uploadMessageMediaV2 sends every field with the exact value and order", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validUploadResponse()));

  await uploadMessageMediaV2(PARAMS, fetchImpl);

  const form = readForm(calls[0]);
  assert.deepEqual([...form.keys()], [
    "kind",
    "toUserUuid",
    "encryption",
    "durationMs",
    "contentType",
    "file",
  ]);
  assert.equal(form.get("kind"), "video");
  assert.equal(form.get("toUserUuid"), TO_USER);
  assert.equal(form.get("durationMs"), "4200");
  assert.equal(form.get("contentType"), "video/mp4");

  const encryption = form.get("encryption");
  assert.equal(typeof encryption, "string");
  assert.deepEqual(JSON.parse(String(encryption)), {
    version: 2,
    algorithm: "xchacha20-poly1305-stream",
    chunkSize: 65536,
    size: 130000,
  });
});

test("uploadMessageMediaV2 sends the file as a typed, named part", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validUploadResponse()));

  await uploadMessageMediaV2(PARAMS, fetchImpl);

  const form = readForm(calls[0]);
  const file = form.get("file");
  assert.ok(file instanceof File, "file part must be a File");
  assert.equal(file.name, "asset.bin");
  assert.equal(file.type, "video/mp4");
  assert.deepEqual(new Uint8Array(await file.arrayBuffer()), FILE_BYTES);
});

test("uploadMessageMediaV2 omits durationMs when it is not given", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validUploadResponse()));

  await uploadMessageMediaV2({ ...PARAMS, durationMs: undefined }, fetchImpl);

  const form = readForm(calls[0]);
  assert.equal(form.has("durationMs"), false);
  assert.deepEqual([...form.keys()], [
    "kind",
    "toUserUuid",
    "encryption",
    "contentType",
    "file",
  ]);
});

// ── response parsing ─────────────────────────────────────────────────────────

test("uploadMessageMediaV2 parses the upload result", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse(validUploadResponse()));

  const result = await uploadMessageMediaV2(PARAMS, fetchImpl);

  assert.deepEqual(result, {
    mediaAssetUuid: ASSET,
    kind: "video",
    size: 130000,
    streamLength: 130101,
  });
});

test("uploadMessageMediaV2 accepts zero size and the header-only stream length", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ mediaAssetUuid: ASSET, kind: "voice", size: 0, streamLength: 24 }),
  );

  const result = await uploadMessageMediaV2({ ...PARAMS, kind: "voice" }, fetchImpl);

  assert.deepEqual(result, {
    mediaAssetUuid: ASSET,
    kind: "voice",
    size: 0,
    streamLength: 24,
  });
});

test("uploadMessageMediaV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object (array)", body: [] },
    { label: "non-object (string)", body: "ok" },
    { label: "non-object (null)", body: null },
    { label: "missing mediaAssetUuid", body: { kind: "image", size: 1, streamLength: 42 } },
    {
      label: "empty mediaAssetUuid",
      body: { mediaAssetUuid: "  ", kind: "image", size: 1, streamLength: 42 },
    },
    {
      label: "non-string mediaAssetUuid",
      body: { mediaAssetUuid: 5, kind: "image", size: 1, streamLength: 42 },
    },
    { label: "missing kind", body: { mediaAssetUuid: ASSET, size: 1, streamLength: 42 } },
    {
      label: "unknown kind",
      body: { mediaAssetUuid: ASSET, kind: "audio", size: 1, streamLength: 42 },
    },
    {
      label: "negative size",
      body: { mediaAssetUuid: ASSET, kind: "image", size: -1, streamLength: 42 },
    },
    {
      label: "fractional size",
      body: { mediaAssetUuid: ASSET, kind: "image", size: 1.5, streamLength: 42 },
    },
    {
      label: "string size",
      body: { mediaAssetUuid: ASSET, kind: "image", size: "1", streamLength: 42 },
    },
    { label: "missing size", body: { mediaAssetUuid: ASSET, kind: "image", streamLength: 42 } },
    {
      label: "negative streamLength",
      body: { mediaAssetUuid: ASSET, kind: "image", size: 1, streamLength: -24 },
    },
    {
      label: "fractional streamLength",
      body: { mediaAssetUuid: ASSET, kind: "image", size: 1, streamLength: 24.5 },
    },
    { label: "missing streamLength", body: { mediaAssetUuid: ASSET, kind: "image", size: 1 } },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(() => uploadMessageMediaV2(PARAMS, fetchImpl), label);
  }
});

test("uploadMessageMediaV2 rejects a non-JSON body", async () => {
  const { fetchImpl } = recordingFetch(() => new Response("not json", { status: 200 }));

  await expectPlainError(() => uploadMessageMediaV2(PARAMS, fetchImpl), "non-JSON body");
});

// ── HTTP errors ──────────────────────────────────────────────────────────────

test("uploadMessageMediaV2 surfaces an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.code", error: "Слишком большой файл." }, 413),
  );

  await assert.rejects(
    () => uploadMessageMediaV2(PARAMS, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 413);
      assert.equal(error.code, "test.code");
      return true;
    },
  );
});
