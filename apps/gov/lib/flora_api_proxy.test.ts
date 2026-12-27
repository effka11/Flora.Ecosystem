import assert from "node:assert/strict";
import test from "node:test";
import { NextRequest } from "next/server";
import {
  proxyFloraApiRequest,
  proxyFscpEpochCheck,
  resetGovFscpEpochCheckRateLimitForTests,
} from "./flora_api_proxy";

test("auth proxy keeps refresh credentials out of browser-readable storage", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    await t.test("replaces login refreshToken with the http-only marker", async () => {
      globalThis.fetch = (async () =>
        Response.json({
          accessToken: "access-token",
          refreshToken: "session-id.secret",
          expiresAt: "2030-01-01T00:00:00Z",
        })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("http://localhost:3001/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "correct horse battery staple" }),
          headers: {
            "content-type": "application/json",
            origin: "http://localhost:3001",
          },
        }),
      );

      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.refreshToken, "http-only");
      assert.doesNotMatch(JSON.stringify(payload), /session-id\.secret/);
    });

    await t.test("sets flora_refresh as HttpOnly without Secure outside production", async () => {
      assert.notEqual(process.env.NODE_ENV, "production");

      globalThis.fetch = (async () =>
        Response.json({
          accessToken: "access-token",
          refreshToken: "session-id.secret",
          expiresAt: "2030-01-01T00:00:00Z",
        })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("http://localhost:3001/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "correct horse battery staple" }),
          headers: {
            "content-type": "application/json",
            origin: "http://localhost:3001",
          },
        }),
      );

      const setCookie = response.headers.get("set-cookie") ?? "";
      assert.match(setCookie, /flora_refresh=session-id\.secret/);
      assert.doesNotMatch(setCookie, /__Host-flora_refresh=/);
      assert.match(setCookie, /HttpOnly/);
      assert.doesNotMatch(setCookie, /(?:^|;\s*)Secure(?:;|$)/);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("does not forward the Cookie request header upstream", async () => {
      let upstreamCookie: string | null = "unset";
      globalThis.fetch = (async (_input, init) => {
        upstreamCookie = new Headers(init?.headers).get("cookie");
        return Response.json({
          accessToken: "access-token",
          refreshToken: "session-id.secret",
          expiresAt: "2030-01-01T00:00:00Z",
        });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("http://localhost:3001/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=should-not-forward",
            origin: "http://localhost:3001",
          },
        }),
      );

      assert.equal(response.status, 200);
      assert.equal(upstreamCookie, null);
    });
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

test("gov proxy rejects cross-origin browser requests and unsafe paths", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    await t.test("rejects cross-origin and cross-site browser state-changing requests", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json({});
      }) as typeof fetch;

      const crossOrigin = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: { "content-type": "application/json", origin: "https://evil.example" },
        }),
      );
      assert.equal(crossOrigin.status, 403);
      assert.equal(called, false);

      const crossSite = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: { "content-type": "application/json", "sec-fetch-site": "cross-site" },
        }),
      );
      assert.equal(crossSite.status, 403);
      assert.equal(called, false);

      const crossOriginWrite = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/me/blocks/alice", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            origin: "https://evil.example",
            authorization: "Bearer access-token",
          },
        }),
      );
      assert.equal(crossOriginWrite.status, 403);
      assert.equal(called, false);
    });

    await t.test("keeps native clients without browser markers working", async () => {
      globalThis.fetch = (async () =>
        Response.json({
          accessToken: "native-access",
          refreshToken: "native-refresh",
          expiresAt: "2030-01-01T00:00:00Z",
        })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: { "content-type": "application/json", "x-flora-client": "android/0.16.0" },
        }),
      );

      assert.equal(response.status, 200);
      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.refreshToken, "native-refresh");
      assert.equal(response.headers.get("set-cookie"), null);
    });

    await t.test("rejects non-JSON browser login and oversized bodies", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json({});
      }) as typeof fetch;

      const nonJson = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: { "content-type": "text/plain", origin: "https://gov.flora.example" },
        }),
      );
      assert.equal(nonJson.status, 415);
      assert.equal(called, false);

      const oversize = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/auth/login", {
          method: "POST",
          body: "x".repeat(64 * 1024 + 1),
          headers: { "content-type": "application/json", origin: "https://gov.flora.example" },
        }),
      );
      assert.equal(oversize.status, 413);
      assert.equal(called, false);
    });

    await t.test("allows a D2D recovery envelope above the JSON cap up to its 4 MiB route limit", async () => {
      let upstreamLength = 0;
      globalThis.fetch = (async (_input, init) => {
        upstreamLength = new Uint8Array(init?.body as ArrayBuffer).byteLength;
        return new Response(null, { status: 204 });
      }) as typeof fetch;
      const payload = "x".repeat(2 * 1024 * 1024 + 10);

      const response = await proxyFloraApiRequest(
        new NextRequest(
          "https://gov.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/recover-key",
          {
            method: "POST",
            body: payload,
            headers: {
              "content-type": "application/json",
              origin: "https://gov.flora.example",
              authorization: "Bearer access-token",
            },
          },
        ),
      );

      assert.equal(response.status, 204);
      assert.equal(upstreamLength, payload.length);
    });

    await t.test("rejects a D2D recovery envelope above the 4 MiB route limit before upstream", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest(
          "https://gov.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/recover-key",
          {
            method: "POST",
            body: "x".repeat(4 * 1024 * 1024 + 64 * 1024 + 1),
            headers: {
              "content-type": "application/json",
              origin: "https://gov.flora.example",
              authorization: "Bearer access-token",
            },
          },
        ),
      );

      assert.equal(response.status, 413);
      assert.equal(called, false);
    });

    await t.test("allows a messaging upload body above the JSON cap up to its route limit", async () => {
      let upstreamLength = 0;
      globalThis.fetch = (async (_input, init) => {
        upstreamLength = new Uint8Array(init?.body as ArrayBuffer).byteLength;
        return new Response(null, { status: 204 });
      }) as typeof fetch;
      const payload = "x".repeat(70 * 1024);

      const response = await proxyFloraApiRequest(
        new NextRequest("https://gov.flora.example/api/messaging/media-assets", {
          method: "POST",
          body: payload,
          headers: {
            "content-type": "multipart/form-data; boundary=abc",
            origin: "https://gov.flora.example",
            authorization: "Bearer access-token",
          },
        }),
      );
      assert.equal(response.status, 204);
      assert.equal(upstreamLength, payload.length);
    });

    await t.test("rejects encoded path escapes before reaching upstream", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json({});
      }) as typeof fetch;

      for (const path of [
        "/api/auth/foo%2Fbar",
        "/api/auth/..%2F..%2F_internal%2Ffscp%2Fepoch-check",
        "/api/auth/foo%5Cbar",
        "/api/auth/foo%00bar",
      ]) {
        const response = await proxyFloraApiRequest(
          new NextRequest(`https://gov.flora.example${path}`, {
            method: "GET",
            headers: { authorization: "Bearer access-token" },
          }),
        );
        assert.equal(response.status, 400, path);
        assert.equal(called, false, path);
      }
    });
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

function epochRequest(init?: {
  authorization?: string | null;
  origin?: string | null;
  ip?: string;
  body?: string;
}): NextRequest {
  const headers: Record<string, string> = {
    "content-type": "application/json",
    origin: init?.origin ?? "https://gov.flora.example",
    "x-forwarded-for": init?.ip ?? "198.51.100.7",
  };
  if (init?.authorization !== null) {
    headers.authorization = init?.authorization ?? "Bearer access-token";
  }
  return new NextRequest("https://gov.flora.example/api/fscp/epoch-check", {
    method: "POST",
    body: init?.body ?? JSON.stringify({ lastEpoch: 1, lastSequence: 2 }),
    headers,
  });
}

test("gov epoch-check proxy enforces same-origin, bearer, rate limit and forwards internally", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";
  const dto = { currentEpoch: 4, currentSequence: 9, reUnlockRequired: false };

  try {
    await t.test("rejects a missing access token before the upstream hop", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(dto);
      }) as typeof fetch;
      const response = await proxyFscpEpochCheck(epochRequest({ authorization: null }));
      assert.equal(response.status, 401);
      assert.equal(called, false);
    });

    await t.test("rejects a cross-origin caller", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(dto);
      }) as typeof fetch;
      const response = await proxyFscpEpochCheck(epochRequest({ origin: "https://evil.example" }));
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
        return Response.json(dto);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(epochRequest());
      assert.equal(response.status, 200);
      assert.equal(upstreamUrl, "https://flora-api.internal/_internal/fscp/epoch-check");
      assert.equal(upstreamAuth, "Bearer access-token");
      assert.deepEqual(upstreamBody, { lastEpoch: 1, lastSequence: 2 });
      assert.deepEqual(await response.json(), dto);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("rejects an oversized body with 413 before the upstream hop", async () => {
      resetGovFscpEpochCheckRateLimitForTests();
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json(dto);
      }) as typeof fetch;

      const response = await proxyFscpEpochCheck(
        epochRequest({ body: "x".repeat(64 * 1024 + 1) }),
      );
      assert.equal(response.status, 413);
      assert.equal(called, false);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("rate-limits per IP after the fixed-window budget", async () => {
      resetGovFscpEpochCheckRateLimitForTests();
      let upstreamCalls = 0;
      globalThis.fetch = (async () => {
        upstreamCalls += 1;
        return Response.json(dto);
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
    resetGovFscpEpochCheckRateLimitForTests();
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});
