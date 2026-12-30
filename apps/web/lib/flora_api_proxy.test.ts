import assert from "node:assert/strict";
import test from "node:test";
import { NextRequest } from "next/server";
import { cookieReadNamesForEnv, floraApiProxyOptions, proxyFloraApiRequest } from "./flora_api_proxy";
import {
  createWebAuthExclusive,
  type WebLockManagerLike,
} from "./session_store";

class SerialWebLockManager implements WebLockManagerLike {
  private tail: Promise<void> = Promise.resolve();

  request<T>(
    _name: string,
    _options: { signal?: AbortSignal },
    callback: () => Promise<T>,
  ): Promise<T> {
    const result = this.tail.then(callback);
    this.tail = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }
}

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function csrfCookieValue(response: Response): string | null {
  const cookie = response.headers
    .getSetCookie()
    .find((c) => c.startsWith("flora_csrf="));
  if (!cookie) return null;
  return cookie.slice("flora_csrf=".length).split(";")[0] ?? null;
}

test("auth proxy keeps refresh credentials out of browser-readable storage", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    await t.test("moves login refresh token into an HttpOnly cookie", async () => {
      globalThis.fetch = (async () =>
        Response.json({
          accessToken: "access-token",
          refreshToken: "session-id.secret",
          expiresAt: "2030-01-01T00:00:00Z",
        })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "correct horse battery staple" }),
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
          },
        }),
      );

      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.refreshToken, "http-only");
      assert.doesNotMatch(JSON.stringify(payload), /session-id\.secret/);
      assert.match(response.headers.get("set-cookie") ?? "", /flora_refresh=session-id\.secret/);
      assert.match(response.headers.get("set-cookie") ?? "", /flora_media_access=access-token/);
      assert.match(response.headers.get("set-cookie") ?? "", /HttpOnly/);
      assert.match(response.headers.get("set-cookie") ?? "", /SameSite=Strict/);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("uses the HttpOnly cookie for refresh and rotates it", async () => {
      let forwardedBody: unknown;
      globalThis.fetch = (async (_input, init) => {
        forwardedBody = await new Response(init?.body).json();
        return Response.json({
          accessToken: "next-access-token",
          refreshToken: "session-id.next-secret",
          expiresAt: "2030-01-01T00:15:00Z",
        });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: JSON.stringify({ refreshToken: "http-only" }),
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=session-id.old-secret",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.deepEqual(forwardedBody, { refreshToken: "session-id.old-secret" });
      assert.match(response.headers.get("set-cookie") ?? "", /session-id\.next-secret/);
      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.refreshToken, "http-only");
    });

    await t.test("lifts a leftover __Host-flora_refresh cookie in non-prod", async () => {
      let forwardedBody: unknown;
      globalThis.fetch = (async (_input, init) => {
        forwardedBody = await new Response(init?.body).json();
        return Response.json({
          accessToken: "next-access-token",
          refreshToken: "session-id.next-secret",
          expiresAt: "2030-01-01T00:15:00Z",
        });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            cookie: "__Host-flora_refresh=session-id.legacy-host-secret",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 200);
      assert.deepEqual(forwardedBody, {
        refreshToken: "session-id.legacy-host-secret",
      });
      const setCookie = response.headers.get("set-cookie") ?? "";
      assert.match(setCookie, /flora_refresh=session-id\.next-secret/);
      assert.match(setCookie, /__Host-flora_refresh=;[^,]*Max-Age=0/);
      const clearedHost = response.headers
        .getSetCookie()
        .find((cookie) => cookie.startsWith("__Host-flora_refresh="));
      assert.ok(clearedHost);
      assert.match(clearedHost, /Secure/);
      assert.match(clearedHost, /Max-Age=0/);
    });

    await t.test("rejects a browser refresh without cookie or token and clears cookies", async () => {
      let calledUpstream = false;
      globalThis.fetch = (async () => {
        calledUpstream = true;
        return Response.json({});
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            cookie: "flora_csrf=old-csrf",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 401);
      assert.equal(calledUpstream, false);
      const setCookies = response.headers.getSetCookie();
      assert.ok(setCookies.some((c) => c.startsWith("flora_refresh=") && /Max-Age=0/.test(c)));
      assert.ok(setCookies.some((c) => c.startsWith("flora_csrf=") && /Max-Age=0/.test(c)));
      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.error, "Invalid or expired refresh token.");
    });

    await t.test("forwards an explicit browser token refresh when the cookie is absent", async () => {
      let forwardedBody: unknown;
      globalThis.fetch = (async (_input, init) => {
        forwardedBody = await new Response(init?.body).json();
        return Response.json({
          accessToken: "next-access-token",
          refreshToken: "http-only",
          expiresAt: "2030-01-01T00:15:00Z",
        });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: JSON.stringify({ refreshToken: "legacy-token" }),
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 200);
      assert.deepEqual(forwardedBody, { refreshToken: "legacy-token" });
    });

    await t.test("expires the cookie when refresh authorization fails", async () => {
      globalThis.fetch = (async () =>
        Response.json({ error: "unauthorized" }, { status: 401 })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: JSON.stringify({ refreshToken: "http-only" }),
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=session-id.expired-secret",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 401);
      assert.match(response.headers.get("set-cookie") ?? "", /Max-Age=0/);
      assert.match(response.headers.get("set-cookie") ?? "", /flora_media_access=/);
      const clearedHost = response.headers
        .getSetCookie()
        .find((cookie) => cookie.startsWith("__Host-flora_refresh="));
      assert.ok(clearedHost);
      assert.match(clearedHost, /Secure/);
      assert.match(clearedHost, /Max-Age=0/);
    });

    await t.test("does not spend a refresh cookie for a cross-origin request", async () => {
      let calledUpstream = false;
      globalThis.fetch = (async () => {
        calledUpstream = true;
        return Response.json({});
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/refresh", {
          method: "POST",
          body: JSON.stringify({ refreshToken: "http-only" }),
          headers: {
            "content-type": "application/json",
            cookie: "flora_refresh=session-id.secret",
            origin: "https://compromised-sibling.flora.example",
          },
        }),
      );

      assert.equal(response.status, 403);
      assert.equal(calledUpstream, false);
      assert.match(response.headers.get("set-cookie") ?? "", /Max-Age=0/);
      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.error, "Cross-origin refresh is not allowed.");
    });

    await t.test(
      "allows cookie refresh when browser Origin is https but NextURL is http",
      async () => {
        let forwardedBody: unknown;
        globalThis.fetch = (async (_input, init) => {
          forwardedBody = await new Response(init?.body).json();
          return Response.json({
            accessToken: "next-access-token",
            refreshToken: "session-id.next-secret",
            expiresAt: "2030-01-01T00:15:00Z",
          });
        }) as typeof fetch;

        // Behind nginx Next often sees http://host while the browser Origin is https://host.
        const response = await proxyFloraApiRequest(
          new NextRequest("http://social.flora.example/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: "flora_refresh=session-id.old-secret",
              "x-forwarded-proto": "https",
              origin: "https://social.flora.example",
            },
          }),
        );

        assert.equal(response.status, 200);
        assert.deepEqual(forwardedBody, { refreshToken: "session-id.old-secret" });
      },
    );

    await t.test(
      "allows cookie refresh when Next listens on loopback and nginx sets Host",
      async () => {
        let forwardedBody: unknown;
        globalThis.fetch = (async (_input, init) => {
          forwardedBody = await new Response(init?.body).json();
          return Response.json({
            accessToken: "next-access-token",
            refreshToken: "session-id.next-secret",
            expiresAt: "2030-01-01T00:15:00Z",
          });
        }) as typeof fetch;

        const response = await proxyFloraApiRequest(
          new NextRequest("http://127.0.0.1:3000/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: "flora_refresh=session-id.old-secret",
              host: "social.flora.example",
              "x-forwarded-proto": "https",
              origin: "https://social.flora.example",
              "sec-fetch-site": "same-origin",
            },
          }),
        );

        assert.equal(response.status, 200);
        assert.deepEqual(forwardedBody, { refreshToken: "session-id.old-secret" });
      },
    );

    await t.test(
      "rejects forged X-Forwarded-Host that does not match nginx Host",
      async () => {
        let calledUpstream = false;
        globalThis.fetch = (async () => {
          calledUpstream = true;
          return Response.json({});
        }) as typeof fetch;

        const response = await proxyFloraApiRequest(
          new NextRequest("http://127.0.0.1:3000/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: "flora_refresh=session-id.secret",
              host: "social.flora.example",
              "x-forwarded-proto": "https",
              "x-forwarded-host": "evil.flora.example",
              origin: "https://evil.flora.example",
            },
          }),
        );

        assert.equal(response.status, 403);
        assert.equal(calledUpstream, false);
        assert.match(response.headers.get("set-cookie") ?? "", /Max-Age=0/);
      },
    );

    await t.test(
      "rejects cross-site sec-fetch-site with foreign Origin",
      async () => {
        let calledUpstream = false;
        globalThis.fetch = (async () => {
          calledUpstream = true;
          return Response.json({});
        }) as typeof fetch;

        const response = await proxyFloraApiRequest(
          new NextRequest("https://social.flora.example/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: "flora_refresh=session-id.secret",
              origin: "https://evil.flora.example",
              "sec-fetch-site": "cross-site",
            },
          }),
        );

        assert.equal(response.status, 403);
        assert.equal(calledUpstream, false);
        assert.match(response.headers.get("set-cookie") ?? "", /Max-Age=0/);
      },
    );

    await t.test("preserves token pairs for native clients using SecureStore", async () => {
      globalThis.fetch = (async () =>
        Response.json({
          accessToken: "native-access",
          refreshToken: "native-refresh",
          expiresAt: "2030-01-01T00:00:00Z",
        })) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://origin.flora.example/api/auth/login", {
          method: "POST",
          body: JSON.stringify({ login: "alice", password: "secret" }),
          headers: {
            "content-type": "application/json",
            "x-flora-client": "android/0.7.0",
          },
        }),
      );

      const payload = (await response.json()) as Record<string, unknown>;
      assert.equal(payload.refreshToken, "native-refresh");
      assert.equal(response.headers.get("set-cookie"), null);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("lifts flora_media_access cookie into Authorization when absent", async () => {
      let upstreamAuthorization: string | null = null;
      let upstreamCookie: string | null = null;
      globalThis.fetch = (async (_input, init) => {
        const headers = new Headers(init?.headers);
        upstreamAuthorization = headers.get("authorization");
        upstreamCookie = headers.get("cookie");
        return new Response(new Uint8Array([0x8f, 0x46, 0x52, 0x49]), {
          status: 200,
          headers: { "content-type": "image/fri" },
        });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest(
          "https://social.flora.example/api/auth/posts/images/019fe0b6-01b8-7943-a62a-2414910e0027?fmt=fri",
          {
            method: "GET",
            headers: {
              accept: "image/fri",
              cookie: "flora_refresh=session-id.secret; flora_media_access=media-jwt-token",
            },
          },
        ),
      );

      assert.equal(response.status, 200);
      assert.equal(upstreamAuthorization, "Bearer media-jwt-token");
      assert.equal(upstreamCookie, null);
    });

    await t.test("lifts __Host-flora_media_access cookie into Authorization when absent", async () => {
      let upstreamAuthorization: string | null = null;
      globalThis.fetch = (async (_input, init) => {
        upstreamAuthorization = new Headers(init?.headers).get("authorization");
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/posts/videos/vid/poster?fmt=fri", {
          method: "GET",
          headers: {
            cookie: "__Host-flora_media_access=host-media-jwt",
          },
        }),
      );

      assert.equal(response.status, 204);
      assert.equal(upstreamAuthorization, "Bearer host-media-jwt");
    });

    await t.test("prefers __Host-flora_media_access over bare flora_media_access", async () => {
      let upstreamAuthorization: string | null = null;
      globalThis.fetch = (async (_input, init) => {
        upstreamAuthorization = new Headers(init?.headers).get("authorization");
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/me", {
          method: "GET",
          headers: {
            cookie:
              "flora_media_access=bare-media-jwt; __Host-flora_media_access=host-media-jwt",
          },
        }),
      );

      assert.equal(response.status, 204);
      assert.equal(upstreamAuthorization, "Bearer host-media-jwt");
    });

    await t.test("does not override an explicit Authorization header with media cookie", async () => {
      let upstreamAuthorization: string | null = null;
      globalThis.fetch = (async (_input, init) => {
        upstreamAuthorization = new Headers(init?.headers).get("authorization");
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/me", {
          method: "GET",
          headers: {
            authorization: "Bearer explicit-access",
            cookie: "flora_media_access=media-jwt-token",
          },
        }),
      );

      assert.equal(response.status, 204);
      assert.equal(upstreamAuthorization, "Bearer explicit-access");
    });

    await t.test("keeps refresh Set-Cookie when the browser Origin is CORS-allowed", async () => {
      const originalCors = process.env.FLORA_AUTH_PROXY_CORS_ORIGINS;
      process.env.FLORA_AUTH_PROXY_CORS_ORIGINS = "https://social.flora-s.net";
      const assertRefreshCookie = (response: Response, token: string) => {
        assert.equal(response.headers.get("access-control-allow-origin"), "https://social.flora-s.net");
        const refresh = response.headers.getSetCookie().find((cookie) => {
          return cookie.startsWith(`flora_refresh=${token}`) && /Max-Age=604800/.test(cookie);
        });
        assert.ok(refresh);
        assert.match(refresh, /HttpOnly/);
        assert.match(refresh, /Max-Age=604800/);
      };
      try {
        globalThis.fetch = (async () =>
          Response.json({
            accessToken: "access-token",
            refreshToken: "session-id.secret",
            expiresAt: "2030-01-01T00:00:00Z",
          })) as typeof fetch;

        const login = await proxyFloraApiRequest(
          new NextRequest("https://social.flora-s.net/api/auth/login", {
            method: "POST",
            body: JSON.stringify({ login: "alice", password: "correct horse battery staple" }),
            headers: {
              "content-type": "application/json",
              origin: "https://social.flora-s.net",
            },
          }),
        );
        assertRefreshCookie(login, "session-id.secret");

        globalThis.fetch = (async () =>
          Response.json({
            accessToken: "next-access-token",
            refreshToken: "session-id.next-secret",
            expiresAt: "2030-01-01T00:15:00Z",
          })) as typeof fetch;

        const refresh = await proxyFloraApiRequest(
          new NextRequest("https://social.flora-s.net/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: "flora_refresh=session-id.secret",
              origin: "https://social.flora-s.net",
            },
          }),
        );
        assert.equal(refresh.status, 200);
        assertRefreshCookie(refresh, "session-id.next-secret");
      } finally {
        if (originalCors === undefined) delete process.env.FLORA_AUTH_PROXY_CORS_ORIGINS;
        else process.env.FLORA_AUTH_PROXY_CORS_ORIGINS = originalCors;
      }
    });

    await t.test("Web Lock orders a stale proxy refresh response before a new login cookie", async () => {
      const refreshResponse = deferred();
      const refreshStarted = deferred();
      let loginReachedUpstream = false;
      let browserRefreshCookie = "session-id.r1";

      globalThis.fetch = (async (input) => {
        const url = String(input);
        if (url.endsWith("/api/auth/refresh")) {
          refreshStarted.resolve();
          await refreshResponse.promise;
          return Response.json({
            accessToken: "access-r2",
            refreshToken: "session-id.r2",
            expiresAt: "2030-01-01T00:15:00Z",
          });
        }
        loginReachedUpstream = true;
        return Response.json({
          accessToken: "access-r3",
          refreshToken: "session-id.r3",
          expiresAt: "2030-01-01T00:30:00Z",
        });
      }) as typeof fetch;

      const lockManager = new SerialWebLockManager();
      const exclusive = createWebAuthExclusive({
        getLockManager: () => lockManager,
        waitMs: 1_000,
      });
      const applyCookie = async (request: NextRequest) => {
        const response = await proxyFloraApiRequest(request);
        const setCookie = response.headers.get("set-cookie") ?? "";
        const match = setCookie.match(/(?:__Host-)?flora_refresh=([^;,\s]+)/);
        if (match?.[1]) browserRefreshCookie = match[1];
      };

      const staleRefresh = exclusive(() =>
        applyCookie(
          new NextRequest("https://social.flora.example/api/auth/refresh", {
            method: "POST",
            body: "{}",
            headers: {
              "content-type": "application/json",
              cookie: `flora_refresh=${browserRefreshCookie}`,
              origin: "https://social.flora.example",
            },
          }),
        ),
      );
      await refreshStarted.promise;

      const newLogin = exclusive(() =>
        applyCookie(
          new NextRequest("https://social.flora.example/api/auth/login", {
            method: "POST",
            body: JSON.stringify({ email: "alice@example.test", password: "secret" }),
            headers: {
              "content-type": "application/json",
              origin: "https://social.flora.example",
            },
          }),
        ),
      );
      await Promise.resolve();
      assert.equal(loginReachedUpstream, false);

      refreshResponse.resolve();
      await Promise.all([staleRefresh, newLogin]);
      assert.equal(browserRefreshCookie, "session-id.r3");
      assert.equal(loginReachedUpstream, true);
    });
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

test("bootstraps a CSRF cookie for pre-existing sessions", async () => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    let upstreamCalls = 0;
    globalThis.fetch = (async () => {
      upstreamCalls += 1;
      return Response.json({ userUuid: "u-1", username: "alice", displayName: "Alice" });
    }) as typeof fetch;

    // Legacy session: refresh cookie + access token, but no CSRF cookie yet.
    const bootstrap = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/auth/me", {
        method: "GET",
        headers: {
          origin: "https://social.flora.example",
          cookie: "flora_refresh=legacy-refresh",
          authorization: "Bearer access-token",
        },
      }),
    );
    assert.equal(bootstrap.status, 200);
    const csrf = csrfCookieValue(bootstrap);
    assert.ok(csrf && csrf.length >= 32, "bootstrap must issue a CSRF cookie");
    assert.equal(upstreamCalls, 1);

    // Next state-changing request with the bootstrapped token succeeds.
    upstreamCalls = 0;
    const ok = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/auth/me/2fa/enable", {
        method: "POST",
        body: "{}",
        headers: {
          "content-type": "application/json",
          origin: "https://social.flora.example",
          authorization: "Bearer access-token",
          cookie: `flora_csrf=${csrf}`,
          "x-flora-csrf": csrf,
        },
      }),
    );
    assert.equal(ok.status, 200);
    assert.equal(upstreamCalls, 1);

    // Without the token it still 403s.
    upstreamCalls = 0;
    const denied = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/auth/me/2fa/enable", {
        method: "POST",
        body: "{}",
        headers: {
          "content-type": "application/json",
          origin: "https://social.flora.example",
          authorization: "Bearer access-token",
        },
      }),
    );
    assert.equal(denied.status, 403);
    assert.equal(upstreamCalls, 0);
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

test("forwards the FCS-2 per-request device proof header upstream", async () => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    let upstreamProof: string | null = null;
    let upstreamCookie: string | null = null;
    globalThis.fetch = (async (_input, init) => {
      const headers = new Headers(init?.headers);
      upstreamProof = headers.get("x-flora-device-proof");
      upstreamCookie = headers.get("cookie");
      return Response.json({ historyBackup: null });
    }) as typeof fetch;

    const proof = '{"deviceUuid":"device-1"}';
    const response = await proxyFloraApiRequest(
      new NextRequest(
        "https://social.flora.example/api/messaging/e2e/history-backup?deviceUuid=device-1",
        {
          method: "GET",
          headers: {
            authorization: "Bearer access-token",
            cookie: "flora_refresh=session-id.secret",
            "x-flora-device-proof": proof,
          },
        },
      ),
    );

    assert.equal(response.status, 200);
    assert.equal(upstreamProof, proof);
    assert.equal(upstreamCookie, null);
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

test("proxy bounds request bodies, rejects path escapes, enforces IP allowlist and __Host- cookies", async (t) => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  const originalEnforce = process.env.FLORA_ENFORCE_IP_ALLOWLIST;
  const originalAllowed = process.env.FLORA_ALLOWED_IPS;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";
  delete process.env.FLORA_ENFORCE_IP_ALLOWLIST;
  delete process.env.FLORA_ALLOWED_IPS;

  try {
    await t.test("rejects an oversized anonymous auth body before upstream", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json({});
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/login", {
          method: "POST",
          body: "x".repeat(64 * 1024 + 1),
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 413);
      assert.equal(called, false);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    await t.test("rejects a declared content-length above the route cap without reading", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return Response.json({});
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/register", {
          method: "POST",
          body: "{}",
          headers: {
            "content-type": "application/json",
            "content-length": "70000",
            origin: "https://social.flora.example",
          },
        }),
      );

      assert.equal(response.status, 413);
      assert.equal(called, false);
    });

    await t.test("rejects a body above the default JSON cap on authenticated routes", async () => {
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/posts", {
          method: "POST",
          body: "x".repeat(2 * 1024 * 1024 + 1),
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=csrf-token",
            "x-flora-csrf": "csrf-token",
          },
        }),
      );

      assert.equal(response.status, 413);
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
          "https://social.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/recover-key",
          {
            method: "POST",
            body: payload,
            headers: {
              "content-type": "application/json",
              origin: "https://social.flora.example",
              authorization: "Bearer access-token",
              cookie: "flora_csrf=csrf-token",
              "x-flora-csrf": "csrf-token",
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
          "https://social.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/recover-key",
          {
            method: "POST",
            body: "x".repeat(4 * 1024 * 1024 + 64 * 1024 + 1),
            headers: {
              "content-type": "application/json",
              origin: "https://social.flora.example",
              authorization: "Bearer access-token",
              cookie: "flora_csrf=csrf-token",
              "x-flora-csrf": "csrf-token",
            },
          },
        ),
      );

      assert.equal(response.status, 413);
      assert.equal(called, false);
    });

    await t.test("allows an upload body above the JSON cap up to its route limit", async () => {
      let upstreamLength = 0;
      globalThis.fetch = (async (_input, init) => {
        upstreamLength = new Uint8Array(init?.body as ArrayBuffer).byteLength;
        return new Response(null, { status: 204 });
      }) as typeof fetch;
      const payload = "x".repeat(70 * 1024);

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/posts/post-1/images", {
          method: "POST",
          body: payload,
          headers: {
            "content-type": "multipart/form-data; boundary=abc",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=csrf-token",
            "x-flora-csrf": "csrf-token",
          },
        }),
      );

      assert.equal(response.status, 204);
      assert.equal(upstreamLength, payload.length);
    });

    await t.test("allows a key backup body above the anonymous auth cap", async () => {
      let upstreamLength = 0;
      globalThis.fetch = (async (_input, init) => {
        upstreamLength = new Uint8Array(init?.body as ArrayBuffer).byteLength;
        return new Response(null, { status: 204 });
      }) as typeof fetch;
      const payload = JSON.stringify({ keyBackup: "k".repeat(100 * 1024) });

      const response = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/messaging/e2e/key-backup", {
          method: "POST",
          body: payload,
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=csrf-token",
            "x-flora-csrf": "csrf-token",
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
        return new Response(null, { status: 200 });
      }) as typeof fetch;

      for (const path of [
        "/api/auth/foo%2Fbar",
        "/api/auth/..%2F..%2F_internal%2Ffscp%2Fepoch-check",
        "/api/auth/foo%5Cbar",
        "/api/auth/foo%00bar",
      ]) {
        const response = await proxyFloraApiRequest(
          new NextRequest(`https://social.flora.example${path}`, {
            method: "GET",
            headers: { authorization: "Bearer access-token" },
          }),
        );
        assert.equal(response.status, 400, path);
        assert.equal(called, false, path);
      }
    });

    await t.test("enforces the IP allowlist inside the proxy for upload routes", async () => {
      process.env.FLORA_ENFORCE_IP_ALLOWLIST = "1";
      process.env.FLORA_ALLOWED_IPS = "203.0.113.5";
      let called = false;
      globalThis.fetch = (async () => {
        called = true;
        return new Response(null, { status: 204 });
      }) as typeof fetch;

      const denied = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/posts/post-1/video", {
          method: "POST",
          body: "x",
          headers: {
            "content-type": "multipart/form-data; boundary=abc",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=csrf-token",
            "x-flora-csrf": "csrf-token",
            "x-forwarded-for": "203.0.113.5, 198.51.100.7",
            "x-real-ip": "198.51.100.7",
          },
        }),
      );
      assert.equal(denied.status, 403);
      assert.equal(called, false);

      const allowed = await proxyFloraApiRequest(
        new NextRequest("https://social.flora.example/api/auth/posts/post-1/video", {
          method: "POST",
          body: "x",
          headers: {
            "content-type": "multipart/form-data; boundary=abc",
            origin: "https://social.flora.example",
            authorization: "Bearer access-token",
            cookie: "flora_csrf=csrf-token",
            "x-flora-csrf": "csrf-token",
            "x-real-ip": "203.0.113.5",
          },
        }),
      );
      assert.equal(allowed.status, 204);
      assert.equal(called, true);
    });

    await t.test("production reads only __Host- refresh and media cookies", () => {
      assert.deepEqual(cookieReadNamesForEnv(true), {
        refresh: ["__Host-flora_refresh"],
        mediaAccess: ["__Host-flora_media_access"],
      });
      assert.deepEqual(cookieReadNamesForEnv(false), {
        refresh: ["__Host-flora_refresh", "flora_refresh"],
        mediaAccess: ["__Host-flora_media_access", "flora_media_access"],
      });
    });
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
    if (originalEnforce === undefined) delete process.env.FLORA_ENFORCE_IP_ALLOWLIST;
    else process.env.FLORA_ENFORCE_IP_ALLOWLIST = originalEnforce;
    if (originalAllowed === undefined) delete process.env.FLORA_ALLOWED_IPS;
    else process.env.FLORA_ALLOWED_IPS = originalAllowed;
  }
});

test("native Bearer clients skip browser CSRF double-submit on state-changing routes", async () => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";

  try {
    const seen: Array<{ method: string; authorization: string | null }> = [];
    globalThis.fetch = (async (_input, init) => {
      seen.push({
        method: init?.method ?? "GET",
        authorization: new Headers(init?.headers).get("authorization"),
      });
      return new Response(null, { status: 204 });
    }) as typeof fetch;

    const put = await proxyFloraApiRequest(
      new NextRequest(
        "https://social.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/bundle",
        {
          method: "PUT",
          body: "{}",
          headers: {
            "content-type": "application/json",
            authorization: "Bearer native-access",
            "x-flora-client": "android/0.16.0",
          },
        },
      ),
    );
    assert.equal(put.status, 204);

    const post = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/messaging/conversations/c-1/messages", {
        method: "POST",
        body: "{}",
        headers: {
          "content-type": "application/json",
          authorization: "Bearer native-access",
          "x-flora-client": "android/0.16.0",
        },
      }),
    );
    assert.equal(post.status, 204);
    assert.deepEqual(seen, [
      { method: "PUT", authorization: "Bearer native-access" },
      { method: "POST", authorization: "Bearer native-access" },
    ]);

    const browser = await proxyFloraApiRequest(
      new NextRequest(
        "https://social.flora.example/api/messaging/e2e/epochs/epoch-1/devices/device-1/bundle",
        {
          method: "PUT",
          body: "{}",
          headers: {
            "content-type": "application/json",
            origin: "https://social.flora.example",
            authorization: "Bearer browser-access",
          },
        },
      ),
    );
    assert.equal(browser.status, 403);
    assert.equal(seen.length, 2);
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
  }
});

test("proxy owns CORS headers and never advertises credentialed cross-origin access", async () => {
  const originalFetch = globalThis.fetch;
  const originalUpstream = process.env.FLORA_API_UPSTREAM;
  const originalCors = process.env.FLORA_AUTH_PROXY_CORS_ORIGINS;
  process.env.FLORA_API_UPSTREAM = "https://flora-api.internal";
  process.env.FLORA_AUTH_PROXY_CORS_ORIGINS = "https://social.flora-s.net";

  try {
    const upstreamCors = {
      "access-control-allow-origin": "https://evil.example",
      "access-control-allow-credentials": "true",
      "access-control-allow-methods": "GET",
      "access-control-allow-headers": "x-evil",
      "access-control-expose-headers": "x-evil",
      "access-control-max-age": "600",
    };
    globalThis.fetch = (async () =>
      Response.json({ ok: true }, { headers: upstreamCors })) as typeof fetch;

    const allowed = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/auth/me", {
        method: "GET",
        headers: { origin: "https://social.flora-s.net" },
      }),
    );
    assert.equal(allowed.status, 200);
    assert.equal(allowed.headers.get("access-control-allow-origin"), "https://social.flora-s.net");
    assert.equal(allowed.headers.get("access-control-allow-credentials"), null);
    assert.equal(allowed.headers.get("access-control-expose-headers"), null);
    assert.equal(allowed.headers.get("access-control-allow-headers"), "Content-Type, Authorization");
    assert.equal(
      allowed.headers.get("access-control-allow-methods"),
      "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS",
    );

    const denied = await proxyFloraApiRequest(
      new NextRequest("https://social.flora.example/api/auth/me", {
        method: "GET",
        headers: { origin: "https://evil.example" },
      }),
    );
    assert.equal(denied.status, 200);
    assert.equal(denied.headers.get("access-control-allow-origin"), null);
    assert.equal(denied.headers.get("access-control-allow-credentials"), null);
    assert.equal(denied.headers.get("access-control-expose-headers"), null);

    const options = floraApiProxyOptions(
      new NextRequest("https://social.flora.example/api/auth/login", {
        method: "OPTIONS",
        headers: { origin: "https://social.flora-s.net" },
      }),
    );
    assert.equal(options.status, 204);
    assert.equal(options.headers.get("access-control-allow-origin"), "https://social.flora-s.net");
    assert.equal(options.headers.get("access-control-allow-credentials"), null);
  } finally {
    globalThis.fetch = originalFetch;
    if (originalUpstream === undefined) delete process.env.FLORA_API_UPSTREAM;
    else process.env.FLORA_API_UPSTREAM = originalUpstream;
    if (originalCors === undefined) delete process.env.FLORA_AUTH_PROXY_CORS_ORIGINS;
    else process.env.FLORA_AUTH_PROXY_CORS_ORIGINS = originalCors;
  }
});
