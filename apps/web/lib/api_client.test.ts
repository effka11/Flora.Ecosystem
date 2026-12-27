import assert from "node:assert/strict";
import test from "node:test";
import { getApiClientConfig } from "@flora/client-core/api";
import { csrfCookieNamesForEnv, initWebApiClient, isAuthRefreshRequest, webApiFetch } from "./api_client";

test("refresh timeout matching parses pathname for every fetch input shape", () => {
  assert.equal(isAuthRefreshRequest("/api/auth/refresh?attempt=2"), true);
  assert.equal(
    isAuthRefreshRequest("https://api.flora.test/v1/api/auth/refresh?attempt=2"),
    true,
  );
  assert.equal(
    isAuthRefreshRequest(
      new URL("https://api.flora.test/api/auth/refresh?attempt=2"),
    ),
    true,
  );
  assert.equal(
    isAuthRefreshRequest(
      new Request("https://api.flora.test/api/auth/refresh?attempt=2"),
    ),
    true,
  );
  assert.equal(isAuthRefreshRequest("/api/auth/refresh-status?attempt=2"), false);
});

test("initWebApiClient enables retry-safe refresh", () => {
  initWebApiClient();
  assert.equal(getApiClientConfig().retrySafeRefreshBackend, true);
});

test("production reads only the __Host- CSRF cookie", () => {
  assert.deepEqual(csrfCookieNamesForEnv(true), ["__Host-flora_csrf"]);
  assert.deepEqual(csrfCookieNamesForEnv(false), ["__Host-flora_csrf", "flora_csrf"]);
});

test("webApiFetch injects the double-submit CSRF header on state-changing requests", async () => {
  const originalFetch = globalThis.fetch;
  const originalDocument = (globalThis as { document?: unknown }).document;
  const captured = { csrf: null as string | null };

  globalThis.document = {
    cookie: "sid=1; flora_csrf=session-bound-token; theme=dark",
  } as Document;
  globalThis.fetch = (async (_input, init) => {
    captured.csrf = new Headers(init?.headers).get("x-flora-csrf");
    return new Response(null, { status: 200 });
  }) as typeof fetch;

  try {
    await webApiFetch("/api/auth/me/blocks/alice", { method: "POST" });
    assert.equal(captured.csrf, "session-bound-token");

    captured.csrf = null;
    await webApiFetch("/api/auth/me", { method: "GET" });
    assert.equal(captured.csrf, null);
  } finally {
    globalThis.fetch = originalFetch;
    if (originalDocument === undefined) {
      delete (globalThis as { document?: unknown }).document;
    } else {
      (globalThis as { document?: unknown }).document = originalDocument;
    }
  }
});
