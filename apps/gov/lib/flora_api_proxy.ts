import type { NextRequest } from "next/server";

const responseHopByHop = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailers",
  "transfer-encoding",
  "upgrade",
  "host",
]);

const forwardableRequestHeaders = new Set([
  "accept",
  "accept-language",
  "authorization",
  "content-type",
  "if-match",
  "if-none-match",
  "if-range",
  "last-event-id",
  "range",
  "user-agent",
  "x-flora-client",
  "x-request-id",
]);

const IS_PRODUCTION = process.env.NODE_ENV === "production";
const REFRESH_COOKIE_NAME = IS_PRODUCTION ? "__Host-flora_refresh" : "flora_refresh";
const REFRESH_COOKIE_MARKER = "http-only";
const REFRESH_COOKIE_MAX_AGE_SECONDS = 7 * 24 * 60 * 60;
const BROWSER_SESSION_PATH = "/api/auth/browser-session";
const AUTH_TOKEN_RESPONSE_PATHS = new Set([
  "/api/auth/login",
  "/api/auth/refresh",
  "/api/auth/verify-registration",
]);
/** Anonymous auth endpoints that must work before a session exists. */
const ANONYMOUS_AUTH_PATHS = new Set([
  "/api/auth/login",
  "/api/auth/refresh",
  "/api/auth/register",
  "/api/auth/verify-registration",
  "/api/auth/cancel-registration",
  "/api/auth/password-reset/start",
  "/api/auth/password-reset/verify",
  "/api/auth/password-reset/complete",
]);
const FSCP_EPOCH_CHECK_INTERNAL_PATH = "/_internal/fscp/epoch-check";
const EPOCH_CHECK_LIMIT_PER_MINUTE = 60;
const EPOCH_CHECK_WINDOW_MS = 60_000;
const EPOCH_CHECK_MAX_BUCKETS = 10_000;

// Per-route body caps mirror the flora-api limits so the BFF never buffers more
// than the upstream would accept.
const ANONYMOUS_AUTH_BODY_LIMIT_BYTES = 64 * 1024;
const DEFAULT_JSON_BODY_LIMIT_BYTES = 2 * 1024 * 1024;
const AVATAR_BODY_LIMIT_BYTES = 2 * 1024 * 1024 + 64 * 1024;
const POST_IMAGES_BODY_LIMIT_BYTES = 5 * 1024 * 1024 * 10 + 4 * 1024 * 1024;
const POST_VIDEO_BODY_LIMIT_BYTES = 200 * 1024 * 1024 + 1024 * 1024;
const MESSAGING_UPLOAD_BODY_LIMIT_BYTES = 37 * 1024 * 1024;
const KEY_BACKUP_BODY_LIMIT_BYTES = 16 * 1024 * 1024;
const HISTORY_BACKUP_BODY_LIMIT_BYTES = 12 * 1024 * 1024;
const EPOCH_CHECK_BODY_LIMIT_BYTES = 64 * 1024;
/** D2D recovery envelope caps upstream at 4 MiB (`FSCP_V2_MAX_D2D_ENVELOPE_BYTES_V2`). */
const D2D_RECOVERY_BODY_LIMIT_BYTES = 4 * 1024 * 1024 + 64 * 1024;

function refreshCookie(value: string, maxAgeSeconds: number): string {
  const secure = IS_PRODUCTION ? "; Secure" : "";
  return `${REFRESH_COOKIE_NAME}=${value}; Path=/; HttpOnly; SameSite=Strict; Max-Age=${maxAgeSeconds}; Priority=High${secure}`;
}

function clearRefreshCookie(): string {
  return refreshCookie("", 0);
}

function refreshTokenFromPayload(payload: Record<string, unknown>): {
  key: "refreshToken" | "RefreshToken";
  token: string;
} | null {
  if (typeof payload.refreshToken === "string" && payload.refreshToken) {
    return { key: "refreshToken", token: payload.refreshToken };
  }
  if (typeof payload.RefreshToken === "string" && payload.RefreshToken) {
    return { key: "RefreshToken", token: payload.RefreshToken };
  }
  return null;
}

/**
 * Public origin as seen by the browser behind nginx.
 * Trust only headers nginx overwrites (`Host`, `X-Forwarded-Proto`).
 * Do not prefer client-controlled `X-Forwarded-Host`.
 */
function requestPublicOrigin(request: NextRequest): string | null {
  const host =
    request.headers.get("host")?.split(",")[0]?.trim() || request.nextUrl.host;
  if (!host) return null;
  const forwardedProto = request.headers
    .get("x-forwarded-proto")
    ?.split(",")[0]
    ?.trim()
    .toLowerCase();
  const proto =
    forwardedProto === "http" || forwardedProto === "https"
      ? forwardedProto
      : request.nextUrl.protocol.replace(/:$/, "") || "https";
  return `${proto}://${host}`;
}

function isSameOrigin(request: NextRequest): boolean {
  const origin = request.headers.get("origin");
  if (!origin) {
    const site = request.headers.get("sec-fetch-site")?.trim().toLowerCase();
    if (site) return site === "same-origin" || site === "none";
    return true;
  }
  try {
    const originUrl = new URL(origin).origin;
    const publicOrigin = requestPublicOrigin(request);
    if (publicOrigin && originUrl === publicOrigin) return true;
    return originUrl === request.nextUrl.origin;
  } catch {
    return false;
  }
}

/** Browser POST/fetch carries Origin and modern browsers also add Sec-Fetch-Site.
 * Native/API clients do not; they must receive refresh tokens for secure device storage.
 * Never use X-Flora-Client for this decision because browser script can forge it.
 */
function usesBrowserCookieSession(request: NextRequest): boolean {
  return request.headers.has("origin") || request.headers.has("sec-fetch-site");
}

function isStateChangingMethod(method: string): boolean {
  return method === "POST" || method === "PUT" || method === "PATCH" || method === "DELETE";
}

/** Reject encoded path escapes before gluing the path onto the upstream base URL. */
function isSafeProxyPathname(pathname: string): boolean {
  if (!pathname.startsWith("/api/")) return false;
  if (pathname.includes("\\") || pathname.includes("\u0000")) return false;
  if (/%(?:2e|2f|5c|00)/i.test(pathname)) return false;
  if (pathname.split("/").some((segment) => segment === "." || segment === "..")) return false;
  if (pathname.includes("/_internal/")) return false;
  return true;
}

function isMessagingUploadPath(pathname: string): boolean {
  if (
    pathname === "/api/messaging/image-assets" ||
    pathname === "/api/messaging/voice-assets" ||
    pathname === "/api/messaging/video-assets" ||
    pathname === "/api/messaging/media-assets"
  ) {
    return true;
  }
  return (
    /^\/api\/messaging\/groups\/[^/]+\/(?:image|voice)-assets$/.test(pathname) ||
    /^\/api\/auth\/messages\/(?:image|voice)-assets$/.test(pathname)
  );
}

function requestBodyLimitBytes(method: string, pathname: string): number {
  if (method === "GET" || method === "HEAD") return 0;
  if (pathname === "/api/auth/profile/avatar") return AVATAR_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/posts\/[^/]+\/video$/.test(pathname)) return POST_VIDEO_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/posts\/[^/]+\/images$/.test(pathname)) return POST_IMAGES_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/communities\/[^/]+\/avatar$/.test(pathname)) {
    return POST_IMAGES_BODY_LIMIT_BYTES;
  }
  if (isMessagingUploadPath(pathname)) return MESSAGING_UPLOAD_BODY_LIMIT_BYTES;
  if (pathname === "/api/messaging/e2e/history-backup") return HISTORY_BACKUP_BODY_LIMIT_BYTES;
  if (
    pathname === "/api/messaging/e2e/key-backup" ||
    pathname === "/api/messaging/e2e/recovery-backup" ||
    pathname === "/api/messaging/e2e/epochs" ||
    pathname === "/api/messaging/e2e/unlock-complete"
  ) {
    return KEY_BACKUP_BODY_LIMIT_BYTES;
  }
  if (/^\/api\/messaging\/e2e\/epochs\/[^/]+\/devices\/[^/]+\/recover-key$/.test(pathname)) {
    return D2D_RECOVERY_BODY_LIMIT_BYTES;
  }
  if (ANONYMOUS_AUTH_PATHS.has(pathname)) return ANONYMOUS_AUTH_BODY_LIMIT_BYTES;
  return DEFAULT_JSON_BODY_LIMIT_BYTES;
}

type BoundedBody = { ok: true; body?: ArrayBuffer } | { ok: false };

async function readBoundedRequestBody(request: NextRequest, maxBytes: number): Promise<BoundedBody> {
  const declared = request.headers.get("content-length");
  if (declared !== null) {
    const length = Number(declared);
    if (!Number.isSafeInteger(length) || length < 0 || length > maxBytes) return { ok: false };
  }
  const stream = request.body;
  if (!stream) return { ok: true };
  const reader = stream.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value || value.byteLength === 0) continue;
      total += value.byteLength;
      if (total > maxBytes) {
        try {
          await reader.cancel();
        } catch {
          // The stream is already closed or errored.
        }
        return { ok: false };
      }
      chunks.push(value);
    }
  } catch {
    return { ok: false };
  } finally {
    reader.releaseLock();
  }
  if (total === 0) return { ok: true };
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { ok: true, body: merged.buffer };
}

function upstreamBase(): string | null {
  const raw = (process.env.FLORA_API_UPSTREAM ?? "").trim().replace(/\/+$/, "");
  return raw.length > 0 ? raw : null;
}

function forwardableHeaders(request: NextRequest): Headers {
  const out = new Headers();
  request.headers.forEach((value, key) => {
    const lower = key.toLowerCase();
    if (!forwardableRequestHeaders.has(lower)) return;
    out.set(key, value);
  });
  return out;
}

/** Forwards the request to flora-api preserving path and query (e.g. /api/auth/*, /api/messaging/*). */
export async function proxyFloraApiRequest(request: NextRequest): Promise<Response> {
  const method = request.method.toUpperCase();
  const pathname = request.nextUrl.pathname;
  if (!isSafeProxyPathname(pathname)) {
    return Response.json(
      { error: "Invalid request path." },
      { status: 400, headers: { "Cache-Control": "no-store" } },
    );
  }
  if (pathname === BROWSER_SESSION_PATH && method === "DELETE") {
    const headers = new Headers({ "Cache-Control": "no-store" });
    headers.set("Set-Cookie", clearRefreshCookie());
    return new Response(null, { status: 204, headers });
  }

  const browserCookieSession = usesBrowserCookieSession(request);
  const isRefresh = pathname === "/api/auth/refresh";
  if (browserCookieSession && isStateChangingMethod(method) && !isSameOrigin(request)) {
    const denied = new Headers({
      "Cache-Control": "no-store",
      "Content-Type": "application/json; charset=utf-8",
    });
    if (isRefresh) denied.set("Set-Cookie", clearRefreshCookie());
    return new Response(
      JSON.stringify({
        error: isRefresh
          ? "Cross-origin refresh is not allowed."
          : "Cross-origin request is not allowed.",
      }),
      { status: 403, headers: denied },
    );
  }
  if (browserCookieSession && method === "POST" && AUTH_TOKEN_RESPONSE_PATHS.has(pathname)) {
    const contentType = request.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (contentType !== "application/json") {
      return Response.json(
        { error: "Unsupported media type." },
        {
          status: 415,
          headers: { "Cache-Control": "no-store", "Content-Type": "application/json; charset=utf-8" },
        },
      );
    }
  }

  const base = upstreamBase();
  if (!base) {
    console.error("Flora API proxy is not configured");
    return Response.json({ error: "Сервис API временно недоступен." }, { status: 503 });
  }

  const targetPath = `${pathname}${request.nextUrl.search}`;
  const targetUrl = `${base}${targetPath}`;

  const headers = forwardableHeaders(request);

  let body: ArrayBuffer | undefined;
  if (method !== "GET" && method !== "HEAD") {
    const bounded = await readBoundedRequestBody(request, requestBodyLimitBytes(method, pathname));
    if (!bounded.ok) {
      return Response.json(
        { error: "Payload too large." },
        {
          status: 413,
          headers: { "Cache-Control": "no-store", "Content-Type": "application/json; charset=utf-8" },
        },
      );
    }
    if (bounded.body) body = bounded.body;
  }
  if (browserCookieSession && isRefresh && method === "POST") {
    const cookieToken = request.cookies.get(REFRESH_COOKIE_NAME)?.value;
    if (cookieToken) {
      body = new TextEncoder().encode(JSON.stringify({ refreshToken: cookieToken })).buffer;
      headers.set("content-type", "application/json");
    }
  }
  if (!body) {
    headers.delete("content-length");
    headers.delete("transfer-encoding");
  }

  let upstream: Response;
  try {
    upstream = await fetch(targetUrl, {
      method,
      headers,
      body,
      redirect: "manual",
    });
  } catch (error) {
    console.error("Flora API upstream request failed", {
      base,
      cause: error instanceof Error ? error.name : "unknown",
    });
    return Response.json({ error: "Сервис API временно недоступен." }, { status: 502 });
  }

  const responseHeaders = new Headers(upstream.headers);
  responseHopByHop.forEach((name) => {
    responseHeaders.delete(name);
  });

  if (AUTH_TOKEN_RESPONSE_PATHS.has(pathname)) {
    responseHeaders.set("Cache-Control", "no-store");

    if (upstream.ok && browserCookieSession) {
      responseHeaders.delete("content-length");
      const responseText = await upstream.text();
      let payload: Record<string, unknown> | null = null;
      try {
        const parsed: unknown = JSON.parse(responseText);
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
          payload = parsed as Record<string, unknown>;
        }
      } catch {
        // Preserve malformed upstream responses so the existing client-side validation rejects them.
      }

      const refresh = payload ? refreshTokenFromPayload(payload) : null;
      if (payload && refresh) {
        delete payload.refreshToken;
        delete payload.RefreshToken;
        payload[refresh.key] = REFRESH_COOKIE_MARKER;
        responseHeaders.set(
          "Set-Cookie",
          refreshCookie(refresh.token, REFRESH_COOKIE_MAX_AGE_SECONDS),
        );
        responseHeaders.set("content-type", "application/json; charset=utf-8");
        return new Response(JSON.stringify(payload), {
          status: upstream.status,
          statusText: upstream.statusText,
          headers: responseHeaders,
        });
      }

      return new Response(responseText, {
        status: upstream.status,
        statusText: upstream.statusText,
        headers: responseHeaders,
      });
    }

    if (browserCookieSession && isRefresh && (upstream.status === 401 || upstream.status === 403)) {
      responseHeaders.set("Set-Cookie", clearRefreshCookie());
    }
  }

  if (
    browserCookieSession &&
    upstream.ok &&
    (pathname === "/api/auth/logout" || pathname === "/api/auth/delete-account")
  ) {
    responseHeaders.set("Set-Cookie", clearRefreshCookie());
  }

  return new Response(upstream.body, {
    status: upstream.status,
    statusText: upstream.statusText,
    headers: responseHeaders,
  });
}

export function floraApiProxyOptions(_request: NextRequest): Response {
  return new Response(null, { status: 204 });
}

type EpochCheckBucket = { start: number; count: number };

const epochCheckBuckets = new Map<string, EpochCheckBucket>();

function epochCheckRateLimitKey(request: NextRequest): string {
  const realIp = request.headers.get("x-real-ip")?.trim();
  const forwardedIp = request.headers
    .get("x-forwarded-for")
    ?.split(",")
    .map((part) => part.trim())
    .filter(Boolean)
    .at(-1);
  return realIp || forwardedIp || "anon";
}

function epochCheckRateLimited(key: string): boolean {
  const now = Date.now();
  const bucket = epochCheckBuckets.get(key);
  if (bucket && now - bucket.start < EPOCH_CHECK_WINDOW_MS) {
    if (bucket.count >= EPOCH_CHECK_LIMIT_PER_MINUTE) return true;
    bucket.count += 1;
    return false;
  }
  if (epochCheckBuckets.size >= EPOCH_CHECK_MAX_BUCKETS) {
    for (const [k, b] of epochCheckBuckets) {
      if (now - b.start >= EPOCH_CHECK_WINDOW_MS) epochCheckBuckets.delete(k);
    }
    if (epochCheckBuckets.size >= EPOCH_CHECK_MAX_BUCKETS) return true;
  }
  epochCheckBuckets.set(key, { start: now, count: 1 });
  return false;
}

/** Test-only: clear in-memory epoch-check rate-limit state between cases. */
export function resetGovFscpEpochCheckRateLimitForTests(): void {
  epochCheckBuckets.clear();
}

/**
 * Gov BFF proxy for FSCP epoch check: same-origin + Bearer access token + per-IP
 * fixed-window rate limit, forwarded to flora-api `/_internal/fscp/epoch-check`.
 * The DTO is returned unchanged.
 */
export async function proxyFscpEpochCheck(request: NextRequest): Promise<Response> {
  if (request.method.toUpperCase() !== "POST") {
    return Response.json({ error: "Method not allowed." }, { status: 405 });
  }
  if (!isSameOrigin(request)) {
    return Response.json(
      { error: "Cross-origin epoch-check is not allowed." },
      { status: 403, headers: { "Cache-Control": "no-store" } },
    );
  }
  const headers = forwardableHeaders(request);
  if (!headers.has("authorization")) {
    return Response.json(
      { error: "Authentication required." },
      { status: 401, headers: { "Cache-Control": "no-store" } },
    );
  }
  if (epochCheckRateLimited(epochCheckRateLimitKey(request))) {
    return Response.json(
      { error: "Too many requests." },
      { status: 429, headers: { "Cache-Control": "no-store" } },
    );
  }

  const base = upstreamBase();
  if (!base) {
    return Response.json({ error: "Сервис API временно недоступен." }, { status: 503 });
  }

  const bounded = await readBoundedRequestBody(request, EPOCH_CHECK_BODY_LIMIT_BYTES);
  if (!bounded.ok) {
    return Response.json(
      { error: "Payload too large." },
      { status: 413, headers: { "Cache-Control": "no-store" } },
    );
  }
  let upstream: Response;
  try {
    upstream = await fetch(`${base}${FSCP_EPOCH_CHECK_INTERNAL_PATH}`, {
      method: "POST",
      headers,
      body: bounded.body && bounded.body.byteLength > 0 ? bounded.body : undefined,
      redirect: "manual",
    });
  } catch {
    return Response.json({ error: "Сервис API временно недоступен." }, { status: 502 });
  }

  const responseHeaders = new Headers(upstream.headers);
  responseHopByHop.forEach((name) => {
    responseHeaders.delete(name);
  });
  responseHeaders.set("Cache-Control", "no-store");
  return new Response(upstream.body, {
    status: upstream.status,
    statusText: upstream.statusText,
    headers: responseHeaders,
  });
}
