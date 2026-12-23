import assert from "node:assert/strict";
import test from "node:test";
import { NextRequest } from "next/server";
import { proxyFloraApiRequest } from "./flora_api_proxy";

function loginResponse(accessToken = "access-token", refreshToken = "session-id.secret") {
  return Response.json({
    accessToken,
    refreshToken,
    expiresAt: "2030-01-01T00:00:00Z",
  });
}

function csrfCookieValue(response: Response): string | null {
  const cookie = response.headers
    .getSetCookie()
    .find((c) => c.startsWith("flora_csrf="));
  if (!cookie) return null;
  return cookie.slice("flora_csrf=".length).split(";")[0] ?? null;
}

function loginRequest(): NextRequest {
  return new NextRequest("https://social.flora.example/api/auth/login", {
    method: "POST",
    body: JSON.stringify({ email: "alice@example.test", password: "secret" }),
    headers: {
      "content-type": "application/json",
      origin: "https://social.flora.example",
    },
  });
}

test("auth adversarial suite — CSRF, fixation, replay, logout", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    await t.test("login issues a browser-readable session CSRF cookie", async () => {
      globalThis.fetch = (async () => loginResponse()) as typeof fetch;
      const response = await proxyFloraApiRequest(loginRequest());

      assert.equal(response.status, 200);
      const csrf = csrfCookieValue(response);
      assert.ok(csrf && csrf.length >= 32, "CSRF token must be a fresh nonce");
      const raw = response.headers.getSetCookie().find((c) => c.startsWith("flora_csrf="));
      assert.ok(raw);
      assert.doesNotMatch(raw, /HttpOnly/);
      assert.match(raw, /SameSite=Strict/);
      assert.match(raw, /Path=\//);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("refresh keeps the CSRF token stable across access rotation", async () => {
      globalThis.fetch = (async () =>
        loginResponse("next-access-token", "session-id.next-secret")) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=session-id.old-secret",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 200);
      assert.equal(csrfCookieValue(response), null, "refresh must not rotate the CSRF token");
    });

    await t.test("fresh logins rotate the CSRF token to neutralize fixation", async () => {
      globalThis.fetch = (async () => loginResponse()) as typeof fetch;
      const first = csrfCookieValue(await proxyFloraApiRequest(loginRequest()));
      const second = csrfCookieValue(await proxyFloraApiRequest(loginRequest()));
      assert.ok(first && second);
      assert.notEqual(first, second);
    });

    await t.test("cookie tossing without the matching header is rejected", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return new Response(null, { status: 200 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/me/blocks/alice", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=attacker-planted-token",
          },
        }),
      );

      assert.equal(response.status, 403);
      assert.equal(called, false);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("a state-changing authenticated route forwards with a valid CSRF token", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/me/blocks/alice", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=session-bound-token",
            "x-flora-csrf": "session-bound-token",
          },
        }),
      );

      assert.equal(response.status, 204);
      assert.equal(called, true);
    });

    await t.test("login never emits an open redirect", async () => {
      globalThis.fetch = (async () => loginResponse()) as typeof fetch;
      const response = await proxyFloraApiRequest(loginRequest());
      assert.equal(response.headers.get("location"), null);
    });

    await t.test("a stolen/revoked refresh clears every auth cookie", async () => {
      globalThis.fetch = (async () =>
        Response.json({ error: "unauthorized" }, { status: 401 })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=session-id.revoked; flora_media_access=old-access; flora_csrf=old-csrf",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 401);
      const setCookies = response.headers.getSetCookie();
      assert.ok(setCookies.some((c) => c.startsWith("flora_refresh=") && /Max-Age=0/.test(c)));
      assert.ok(setCookies.some((c) => c.startsWith("flora_media_access=") && /Max-Age=0/.test(c)));
      assert.ok(setCookies.some((c) => c.startsWith("flora_csrf=") && /Max-Age=0/.test(c)));
    });
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});
