import assert from "node:assert/strict";
import test from "node:test";
import type { FscpTransportRequest } from "@flora/client-core/fscp/wasm";
import { ApiRequestError } from "@/lib/authorized_fetch";
import { createWebFscpTransport, type FscpTransportFetch } from "./transport.js";

const OWNER = "22222222-2222-4222-8222-222222222222";

type RecordedCall = Readonly<{
  path: string;
  method: string | undefined;
  contentType: string | null;
  body: unknown;
}>;

function recordingFetch(
  respond: (call: RecordedCall) => Response | Promise<Response>,
): { fetchImpl: FscpTransportFetch; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const fetchImpl: FscpTransportFetch = async (path, init) => {
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const call: RecordedCall = {
      path,
      method: init?.method,
      contentType: new Headers(init?.headers).get("content-type"),
      body: rawBody === null ? null : (JSON.parse(rawBody) as unknown),
    };
    calls.push(call);
    return respond(call);
  };
  return { fetchImpl, calls };
}

function jsonResponse(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

test("routes each operation to its Social web route", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse({ ok: true }));
  const handle = createWebFscpTransport(fetchImpl);

  const requests: FscpTransportRequest[] = [
    { op: "getE2eState" },
    { op: "getKeyBackup" },
    { op: "putMyE2ePublicKey", payload: { publicKeyBase64: "pub" } },
    { op: "putKeyBackup", payload: { keyBackup: { version: 1 } } },
    { op: "tryGetUserE2ePublicKey", ownerUserUuid: OWNER },
    { op: "checkEpoch", payload: { lastEpoch: 1 } },
  ];
  for (const request of requests) {
    const response = await handle(request);
    assert.deepEqual(response, { ok: true, body: { ok: true } });
  }

  assert.deepEqual(
    calls.map((call) => [call.path, call.method]),
    [
      ["/api/messaging/e2e/state", "GET"],
      ["/api/messaging/e2e/key-backup", "GET"],
      ["/api/auth/me/e2e-public-key", "POST"],
      ["/api/messaging/e2e/key-backup", "POST"],
      [`/api/auth/users/${OWNER}/e2e-public-key`, "GET"],
      ["/api/fscp/epoch-check", "POST"],
    ],
  );
});

test("forwards the facade payload unchanged", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse({ deviceUuid: "dev" }));
  const handle = createWebFscpTransport(fetchImpl);
  const payload = {
    publicKeyBase64: "cHVibGlj",
    nested: { list: [1, 2, 3] },
  };

  const response = await handle({ op: "putMyE2ePublicKey", payload });

  assert.deepEqual(response, { ok: true, body: { deviceUuid: "dev" } });
  assert.deepEqual(calls[0]?.body, payload);
});

test("reports a non-2xx status as a normal answer", async () => {
  for (const status of [404, 409, 500]) {
    const { fetchImpl } = recordingFetch(() => jsonResponse({ error: "x" }, status));
    const response = await createWebFscpTransport(fetchImpl)({ op: "getKeyBackup" });
    assert.deepEqual(response, { ok: false, error: { status } });
  }
});

test("routes the epoch POST to the epochs route with a JSON body", async () => {
  const payload = {
    accountState: "notInitialized",
    newKeyEpochId: "00000000-0000-4000-8000-0000000000e1",
  };
  const { fetchImpl, calls } = recordingFetch(() => new Response(null, { status: 204 }));

  const response = await createWebFscpTransport(fetchImpl)({ op: "postEpochs", payload });

  assert.deepEqual(response, { ok: true, body: null });
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.path, "/api/messaging/e2e/epochs");
  assert.equal(calls[0]?.method, "POST");
  assert.equal(calls[0]?.contentType, "application/json");
  assert.deepEqual(calls[0]?.body, payload);
});

test("reports a refused epoch POST as its status", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse({ code: "epochMismatch" }, 409));
  const response = await createWebFscpTransport(fetchImpl)({
    op: "postEpochs",
    payload: { accountState: "active" },
  });
  assert.deepEqual(response, { ok: false, error: { status: 409 } });
});

test("reports a 404 of the peer-key read as its status for the facade to classify", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse({ error: "not found" }, 404));
  const response = await createWebFscpTransport(fetchImpl)({
    op: "tryGetUserE2ePublicKey",
    ownerUserUuid: OWNER,
  });
  assert.deepEqual(response, { ok: false, error: { status: 404 } });
});

test("maps an aborted call to deadline", async () => {
  const { fetchImpl } = recordingFetch(() => {
    throw new DOMException("The operation was aborted.", "AbortError");
  });
  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });
  assert.deepEqual(response, { ok: false, error: "deadline" });
});

test("maps a thrown network failure to network", async () => {
  const { fetchImpl } = recordingFetch(() => {
    throw new TypeError("Failed to fetch");
  });
  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });
  assert.deepEqual(response, { ok: false, error: "network" });
});

test("maps an unclassifiable throw to protocol", async () => {
  const { fetchImpl } = recordingFetch(() => {
    throw new Error("boom");
  });
  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });
  assert.deepEqual(response, { ok: false, error: "protocol" });
});

test("maps a thrown ApiRequestError to its status", async () => {
  const { fetchImpl } = recordingFetch(() => {
    throw new ApiRequestError(401, "Сессия истекла. Войдите снова.");
  });
  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });
  assert.deepEqual(response, { ok: false, error: { status: 401 } });
});

test("a 2xx with a non-JSON body is a protocol failure", async () => {
  const { fetchImpl } = recordingFetch(
    () => new Response("<html>gateway</html>", { status: 200 }),
  );
  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });
  assert.deepEqual(response, { ok: false, error: "protocol" });
});

test("a 2xx body over the transport limit is a protocol failure and cancels the stream", async () => {
  let cancelled = false;
  let pulls = 0;
  const chunk = new Uint8Array(1024 * 1024).fill(0x61);
  const stream = new ReadableStream<Uint8Array>({
    pull(controller) {
      pulls += 1;
      controller.enqueue(chunk);
    },
    cancel() {
      cancelled = true;
    },
  });
  const { fetchImpl } = recordingFetch(() => new Response(stream, { status: 200 }));

  const response = await createWebFscpTransport(fetchImpl)({ op: "getE2eState" });

  assert.deepEqual(response, { ok: false, error: "protocol" });
  assert.equal(cancelled, true);
  assert.ok(pulls < 100, `the reader stopped early (pulls=${pulls})`);
});

test("an empty 2xx body answers null", async () => {
  const { fetchImpl } = recordingFetch(() => new Response(null, { status: 204 }));
  const response = await createWebFscpTransport(fetchImpl)({ op: "putKeyBackup", payload: {} });
  assert.deepEqual(response, { ok: true, body: null });
});

test("failure envelopes carry no path or credential", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse({ error: "x" }, 500));
  const response = await createWebFscpTransport(fetchImpl)({
    op: "tryGetUserE2ePublicKey",
    ownerUserUuid: OWNER,
  });
  const text = JSON.stringify(response);
  assert.equal(text.includes("/api/"), false);
  assert.equal(text.includes("authorization"), false);
  assert.deepEqual(Object.keys(response).sort(), ["error", "ok"]);
});
