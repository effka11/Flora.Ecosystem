import assert from "node:assert/strict";
import test from "node:test";
import { NextRequest } from "next/server";
import {
  proxyFscpEpochCheck,
  resetFscpEpochCheckRateLimitForTests,
} from "./flora_api_proxy";

function epochRequest(init?: {
  authorization?: string | null;
  csrfCookie?: string | null;
  csrfHeader?: string | null;
  origin?: string | null;
  ip?: string;
  body?: string;
}): NextRequest {
  const headers: Record<string, string> = {
    "content-type": "application/json",
    "x-forwarded-for": init?.ip ?? "198.51.100.7",
  };
  const origin = init?.origin === undefined ? "https://social.flora.example" : init.origin;
  if (origin !== null) headers.origin = origin;
  if (init?.authorization !== null) {
    headers.authorization = init?.authorization ?? "Bearer access-token";
  }
  if (init?.csrfCookie !== null) {
    headers.cookie = init?.csrfCookie ?? "flora_csrf=csrf-token";
  }
  if (init?.csrfHeader !== null) {
    headers["x-flora-csrf"] = init?.csrfHeader ?? "csrf-token";
  }
  return new NextRequest("https://social.flora.example/api/fscp/epoch-check", {
    method: "POST",
    body: init?.body ?? JSON.stringify({ lastEpoch: 1, lastSequence: 2 }),
    headers,
  });
}

const DTO = { currentEpoch: 4, currentSequence: 9, reUnlockRequired: false };

test("epoch-check proxy enforces the shell route table", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    await t.test("rejects a missing access token before the upstream hop", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ authorization: null }),
      );
      assert.equal(response.status, 401);
      assert.equal(called, false);
    });

    await t.test("rejects a missing CSRF double-submit token", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ csrfCookie: null, csrfHeader: null }),
      );
      assert.equal(response.status, 403);
      assert.equal(called, false);
    });

    await t.test("lets a native Bearer client without browser metadata pass", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({
          origin: null,
          csrfCookie: null,
          csrfHeader: null,
          ip: "198.51.100.8",
        }),
      );
      assert.equal(response.status, 200);
      assert.equal(called, true);
    });

    await t.test("rejects a mismatched CSRF double-submit token", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ csrfCookie: "flora_csrf=csrf-token", csrfHeader: "forged-token" }),
      );
      assert.equal(response.status, 403);
      assert.equal(called, false);
    });

    await t.test("rejects a cross-origin caller", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ origin: "https://evil.flora.example" }),
      );
      assert.equal(response.status, 403);
      assert.equal(called, false);
    });

    await t.test("forwards to the internal route and returns the DTO unchanged", async () => {
      let upstreamUrl = "";
      let upstreamAuth = "";
      let upstreamBody: unknown = null;
      globalThis.fetch = (async (input, init) => {
        upstreamUrl = String(input);
        upstreamAuth = new Headers(init?.headers).get("authorization") ?? "";
        upstreamBody = await new Response(init?.body).json();
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(epochRequest());
      assert.equal(response.status, 200);
      assert.equal(upstreamUrl, "https://flora-api.internal/_internal/fscp/epoch-check");
      assert.equal(upstreamAuth, "Bearer access-token");
      assert.deepEqual(upstreamBody, { lastEpoch: 1, lastSequence: 2 });
      assert.deepEqual(await response.json(), DTO);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("maps an upstream 401 and 5xx through unchanged", async () => {
      for (const [status, body] of [
        [401, { error: "unauthorized" }],
        [503, { error: "unavailable" }],
      ] as const) {
        globalThis.fetch = (async () =>
          Response.json(body, { status })) as typeof fetch;
        const response = await proxyFscpEpochCheck(epochRequest());
        assert.equal(response.status, status);
        assert.equal(response.headers.get("cache-control"), "no-store");
      }
    });

    await t.test("rejects an oversized body with 413 before the upstream hop", async () => {
      resetFscpEpochCheckRateLimitForTests();
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(DTO);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ body: "x".repeat(64 * 1024 + 1) }),
      );
      assert.equal(response.status, 413);
      assert.equal(called, false);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("rate-limits per IP after the fixed-window budget", async () => {
      resetFscpEpochCheckRateLimitForTests();
      let upstreamCalls = 0;
      globalThis.fetch = (async () => {
        upstreamCalls += 1;
        return Response.json(DTO);
      }) as typeof fetch;

      for (let i = 0; i < 60; i += 1) {
        const response = await proxyFscpEpochCheck(epochRequest());
        assert.equal(response.status, 200, `request ${i + 1} should pass`);
      }
      assert.equal(upstreamCalls, 60);

      const limited = await proxyFscpEpochCheck(epochRequest());
      assert.equal(limited.status, 429);
      assert.equal(upstreamCalls, 60);
    });
  } finally {
    globalThis.fetch = originalFetch;
    resetFscpEpochCheckRateLimitForTests();
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});
