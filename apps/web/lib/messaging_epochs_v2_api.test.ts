import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@/lib/authorized_fetch";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api.js";
import { postEpochsV2, putV2DeviceBundleV2, type PostEpochsV2Result } from "./messaging_epochs_v2_api.js";

const IDEMPOTENCY = "77777777-7777-4777-8777-777777777777";
const UX_CONFIRMATION = "88888888-8888-4888-8888-888888888888";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const DEVICE_KEY = "33333333-3333-4333-8333-333333333333";

/** Representative `CreateEpochV2RequestDto`; nested/optional fields included. */
const EPOCH_BODY: Record<string, unknown> = {
  idempotencyKey: IDEMPOTENCY,
  uxConfirmationId: UX_CONFIRMATION,
  newKeyEpochId: EPOCH,
  newDeviceKeyId: DEVICE_KEY,
  newEpochAccountIdentityPublicKeyBase64Url: "aWQ+c2ln",
  stepUpToken: "opaque-step-up",
  keyBackup: { version: 2, revision: 1, entries: [{ id: "a", wrapped: "b c" }] },
};

const ACCEPTED: PostEpochsV2Result = { accepted: true };

type RecordedCall = Readonly<{
  path: string;
  method: string | undefined;
  headers: Record<string, string>;
  rawBody: string | null;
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
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const call: RecordedCall = {
      path,
      method: init?.method,
      headers: readHeaders(init),
      rawBody,
      body: rawBody === null ? null : (JSON.parse(rawBody) as unknown),
    };
    calls.push(call);
    return respond(call);
  };
  return { fetchImpl, calls };
}

/** A plain `204 No Content`. */
function emptyNoContent(init: ResponseInit = {}): Response {
  return new Response(null, { status: 204, ...init });
}

/**
 * A `204` that still carries a body and exposes it through `json`/`text`.
 * Any read is counted so a test can prove the client never parses it.
 */
function noContentWithBody(payload: unknown): { response: Response; reads: () => number } {
  const response = emptyNoContent({ headers: { "Content-Type": "application/json" } });
  let reads = 0;
  Object.defineProperty(response, "json", {
    value: async () => {
      reads += 1;
      return payload;
    },
  });
  Object.defineProperty(response, "text", {
    value: async () => {
      reads += 1;
      return JSON.stringify(payload);
    },
  });
  return { response, reads: () => reads };
}

function jsonResponse(body: unknown, status: number): Response {
  return Response.json(body, { status });
}

function expectApiRequestError(
  error: unknown,
  status: number,
  code: string,
): true {
  assert.ok(error instanceof ApiRequestError, "expected an ApiRequestError");
  assert.equal(error.status, status);
  assert.equal(error.code, code);
  return true;
}

// ── transport ────────────────────────────────────────────────────────────────

test("postEpochsV2 posts to the epoch route with JSON headers and the verbatim body", async () => {
  const { fetchImpl, calls } = recordingFetch(() => emptyNoContent());

  const result = await postEpochsV2(EPOCH_BODY, fetchImpl);

  assert.deepEqual(result, ACCEPTED);
  assert.equal(calls.length, 1);
  const call = calls[0];
  assert.ok(call);
  assert.equal(call.path, "/api/messaging/e2e/epochs");
  assert.equal(call.method, "POST");
  assert.equal(call.headers["content-type"], "application/json");
  // Serialized once, in insertion order, with nothing reshaped or re-encoded.
  assert.equal(call.rawBody, JSON.stringify(EPOCH_BODY));
  assert.deepEqual(call.body, EPOCH_BODY);
});

test("postEpochsV2 leaves the caller's body object untouched", async () => {
  const body: Record<string, unknown> = { idempotencyKey: IDEMPOTENCY, nested: { a: 1 } };
  const snapshot = JSON.stringify(body);
  const { fetchImpl } = recordingFetch(() => emptyNoContent());

  await postEpochsV2(body, fetchImpl);

  assert.equal(JSON.stringify(body), snapshot);
});

// ── success ──────────────────────────────────────────────────────────────────

test("postEpochsV2 resolves to accepted on an empty 204", async () => {
  const { fetchImpl } = recordingFetch(() => emptyNoContent({ headers: { "Content-Length": "0" } }));

  const result = await postEpochsV2(EPOCH_BODY, fetchImpl);

  assert.deepEqual(result, ACCEPTED);
});

test("postEpochsV2 ignores a stray 204 body and never reads it", async () => {
  const { response, reads } = noContentWithBody({ unexpected: true });
  const { fetchImpl } = recordingFetch(() => response);

  const result = await postEpochsV2(EPOCH_BODY, fetchImpl);

  assert.deepEqual(result, ACCEPTED);
  assert.equal(reads(), 0, "a 204 body must not be parsed");
});

// ── refusals ─────────────────────────────────────────────────────────────────

test("postEpochsV2 surfaces 403 epochs.step_up_required as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse(
      {
        code: "messaging.e2e.epochs.step_up_required",
        error: "step-up required",
      },
      403,
    ),
  );

  await assert.rejects(() => postEpochsV2(EPOCH_BODY, fetchImpl), (error: unknown) =>
    expectApiRequestError(error, 403, "messaging.e2e.epochs.step_up_required"),
  );
});

test("postEpochsV2 surfaces 409 not_allowed_in_current_account_state as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse(
      {
        code: "messaging.e2e.epochs.not_allowed_in_current_account_state",
        error: "not allowed",
      },
      409,
    ),
  );

  await assert.rejects(() => postEpochsV2(EPOCH_BODY, fetchImpl), (error: unknown) =>
    expectApiRequestError(
      error,
      409,
      "messaging.e2e.epochs.not_allowed_in_current_account_state",
    ),
  );
});

test("postEpochsV2 keeps the status when a refusal carries no code", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse({ error: "boom" }, 500));

  await assert.rejects(() => postEpochsV2(EPOCH_BODY, fetchImpl), (error: unknown) => {
    assert.ok(error instanceof ApiRequestError);
    assert.equal(error.status, 500);
    assert.equal(error.code, undefined);
    return true;
  });
});

// ── putV2DeviceBundleV2 ──────────────────────────────────────────────────────

test("putV2DeviceBundleV2 PUTs the bundle verbatim to the encoded device path", async () => {
  const bundle = { version: 2, bundleRevision: 1, deviceKeyId: DEVICE_KEY };
  const { fetchImpl, calls } = recordingFetch(() => emptyNoContent());

  const result = await putV2DeviceBundleV2(
    { keyEpochId: " epoch/1 ", deviceUuid: " device/1 ", bundle },
    fetchImpl,
  );

  assert.deepEqual(result, { ok: true });
  assert.equal(calls.length, 1);
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/1")}` +
      `/devices/${encodeURIComponent("device/1")}/bundle`,
  );
  assert.equal(calls[0]?.method, "PUT");
  assert.equal(calls[0]?.headers["content-type"], "application/json");
  assert.equal(calls[0]?.rawBody, JSON.stringify(bundle));
  assert.deepEqual(calls[0]?.body, bundle);
});

test("putV2DeviceBundleV2 maps a revision conflict to status and code", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse(
      {
        code: "messaging.e2e.devices.bundle_revision_conflict",
        error: "conflict",
      },
      409,
    ),
  );

  const result = await putV2DeviceBundleV2(
    { keyEpochId: EPOCH, deviceUuid: DEVICE_KEY, bundle: {} },
    fetchImpl,
  );

  assert.deepEqual(result, {
    ok: false,
    status: 409,
    code: "messaging.e2e.devices.bundle_revision_conflict",
  });
});

test("putV2DeviceBundleV2 returns null code for a non-json refusal and propagates transport throws", async () => {
  const { fetchImpl } = recordingFetch(() => new Response("bad gateway", { status: 502 }));
  assert.deepEqual(
    await putV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE_KEY, bundle: {} }, fetchImpl),
    { ok: false, status: 502, code: null },
  );

  const failure = new Error("offline");
  await assert.rejects(
    () =>
      putV2DeviceBundleV2(
        { keyEpochId: EPOCH, deviceUuid: DEVICE_KEY, bundle: {} },
        async () => {
          throw failure;
        },
      ),
    (error: unknown) => error === failure,
  );
});
