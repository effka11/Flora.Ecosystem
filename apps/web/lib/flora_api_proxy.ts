import type { NextRequest } from "next/server";
import { isIpAllowlistAllowed } from "./ip_allowlist";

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
  "x-flora-device-proof",
  "x-request-id",
]);

const IS_PRODUCTION = process.env.NODE_ENV === "production";
const REFRESH_COOKIE_NAME = IS_PRODUCTION ? "__Host-flora_refresh" : "flora_refresh";
/** Cookie name used when *setting* media access (env-specific `__Host-` in production). */
const MEDIA_ACCESS_COOKIE_NAME = IS_PRODUCTION
  ? "__Host-flora_media_access"
  : "flora_media_access";
/** Cookie names accepted when *lifting* to Bearer; production reads only `__Host-`
 * (a sibling subdomain can plant a bare cookie that would otherwise win after logout). */
export function cookieReadNamesForEnv(production: boolean): {
  refresh: readonly string[];
  mediaAccess: readonly string[];
} {
  return production
    ? {
        refresh: ["__Host-flora_refresh"],
        mediaAccess: ["__Host-flora_media_access"],
      }
    : {
        refresh: ["__Host-flora_refresh", "flora_refresh"],
        mediaAccess: ["__Host-flora_media_access", "flora_media_access"],
      };
}
const READ_COOKIE_NAMES = cookieReadNamesForEnv(IS_PRODUCTION);
const MEDIA_ACCESS_COOKIE_READ_NAMES = READ_COOKIE_NAMES.mediaAccess;
/** Accept current and pre-`__Host-` refresh cookies so a name cutover does not look like logout. */
const REFRESH_COOKIE_READ_NAMES = READ_COOKIE_NAMES.refresh;
const REFRESH_COOKIE_MARKER = "http-only";
/** Session-bound double-submit CSRF cookie. Browser-readable by design (no HttpOnly) so same-origin JS can echo it as a header. */
const CSRF_COOKIE_NAME = IS_PRODUCTION ? "__Host-flora_csrf" : "flora_csrf";
const CSRF_HEADER_NAME = "x-flora-csrf";
/** Anonymous auth endpoints must keep working before a session (and its CSRF token) exists. */
const CSRF_EXEMPT_PATHS = new Set([
  "/api/auth/login",
  "/api/auth/refresh",
  "/api/auth/register",
  "/api/auth/verify-registration",
  "/api/auth/cancel-registration",
  "/api/auth/password-reset/start",
  "/api/auth/password-reset/verify",
  "/api/auth/password-reset/complete",
]);
/** flora-api shell-only route registered by P2-S1b; never published to the browser directly. */
const FSCP_EPOCH_CHECK_INTERNAL_PATH = "/_internal/fscp/epoch-check";
const EPOCH_CHECK_LIMIT_PER_MINUTE = 60;
const EPOCH_CHECK_WINDOW_MS = 60_000;
const EPOCH_CHECK_MAX_BUCKETS = 10_000;
const REFRESH_COOKIE_MAX_AGE_SECONDS = 7 * 24 * 60 * 60;
const BROWSER_SESSION_PATH = "/api/auth/browser-session";
const AUTH_TOKEN_RESPONSE_PATHS = new Set([
  "/api/auth/login",
  "/api/auth/refresh",
  "/api/auth/verify-registration",
]);

/** `__Host-` is ignored by the browser unless Secure is present, including when deleting. */
function cookieSecureSuffix(name: string): string {
  return IS_PRODUCTION || name.startsWith("__Host-") ? "; Secure" : "";
}

function refreshCookie(value: string, maxAgeSeconds: number): string {
  return (
    `${REFRESH_COOKIE_NAME}=${value}; Path=/; HttpOnly; SameSite=Strict; Max-Age=${maxAgeSeconds}; Priority=High` +
    cookieSecureSuffix(REFRESH_COOKIE_NAME)
  );
}

function clearRefreshCookie(): string {
  return refreshCookie("", 0);
}

function mediaAccessCookie(value: string): string {
  const secure = IS_PRODUCTION ? "; Secure" : "";
  return `${MEDIA_ACCESS_COOKIE_NAME}=${value}; Path=/; HttpOnly; SameSite=Strict; Priority=High${secure}`;
}

function clearMediaAccessCookie(): string {
  return `${mediaAccessCookie("")}; Max-Age=0`;
}

function generateCsrfToken(): string {
  const bytes = new Uint8Array(16);
  globalThis.crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Double-submit token: readable by same-origin JS (no HttpOnly), bound to the session. */
function csrfCookie(value: string): string {
  return (
    `${CSRF_COOKIE_NAME}=${value}; Path=/; SameSite=Strict; Priority=Medium` +
    cookieSecureSuffix(CSRF_COOKIE_NAME)
  );
}

function clearCsrfCookie(): string {
  return `${CSRF_COOKIE_NAME}=; Path=/; SameSite=Strict; Max-Age=0; Priority=Medium${cookieSecureSuffix(CSRF_COOKIE_NAME)}`;
}

function clearOtherRefreshCookie(): string {
  const other =
    REFRESH_COOKIE_NAME === "__Host-flora_refresh"
      ? "flora_refresh"
      : "__Host-flora_refresh";
  return `${other}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0; Priority=High${cookieSecureSuffix(other)}`;
}

function clearBrowserAuthCookies(headers: Headers): void {
  headers.set("Set-Cookie", clearRefreshCookie());
  headers.append("Set-Cookie", clearOtherRefreshCookie());
  headers.append("Set-Cookie", clearMediaAccessCookie());
  headers.append("Set-Cookie", clearCsrfCookie());
}

function refreshCookieFromRequest(request: NextRequest): string | undefined {
  for (const name of REFRESH_COOKIE_READ_NAMES) {
    const token = request.cookies.get(name)?.value?.trim();
    if (token) return token;
  }
  return undefined;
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

function refreshTokenFromRequestBody(body: ArrayBuffer | undefined): string | null {
  if (!body || body.byteLength === 0) return null;
  try {
    const parsed: unknown = JSON.parse(new TextDecoder().decode(body));
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
    const token = refreshTokenFromPayload(parsed as Record<string, unknown>)?.token.trim();
    return token ? token : null;
  } catch {
    return null;
  }
}

function accessTokenFromPayload(payload: Record<string, unknown>): string | null {
  if (typeof payload.accessToken === "string" && payload.accessToken) {
    return payload.accessToken;
  }
  if (typeof payload.AccessToken === "string" && payload.AccessToken) {
    return payload.AccessToken;
  }
  return null;
}

/**
 * Public origin as seen by the browser behind nginx.
 * Trust only headers nginx overwrites (`Host`, `X-Forwarded-Proto`).
 * Do not prefer client-controlled `X-Forwarded-Host`.
 */
function requestPublicOrigin(request: NextRequest): string | null {
  // Prefer nginx-injected Host; fall back to nextUrl.host (tests / direct listen).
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

/** Same-origin browser requests and explicitly configured CORS origins may establish a session. */
function isTrustedTokenOrigin(request: NextRequest): boolean {
  if (request.headers.get("sec-fetch-site")?.trim().toLowerCase() === "cross-site") return false;
  return isSameOrigin(request) || corsAllowedOrigin(request) !== null;
}

/** Browser POST/fetch carries Origin and modern browsers also add Sec-Fetch-Site.
 * Native/API clients do not; they must receive refresh tokens for secure device storage.
 * Never use X-Flora-Client for this decision because browser script can forge it.
 */
function usesBrowserCookieSession(request: NextRequest): boolean {
  return request.headers.has("origin") || request.headers.has("sec-fetch-site");
}

function csrfTokenFromRequest(request: NextRequest): string | undefined {
  const token = request.cookies.get(CSRF_COOKIE_NAME)?.value?.trim();
  return token || undefined;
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

// Per-route body caps mirror the flora-api route limits so the BFF never buffers
// more than the upstream would accept. Upload paths are tight to their backend caps.
const ANONYMOUS_AUTH_BODY_LIMIT_BYTES = 64 * 1024;
const DEFAULT_JSON_BODY_LIMIT_BYTES = 2 * 1024 * 1024;
const AVATAR_BODY_LIMIT_BYTES = 2 * 1024 * 1024 + 64 * 1024;
const POST_IMAGES_BODY_LIMIT_BYTES = 5 * 1024 * 1024 * 10 + 4 * 1024 * 1024;
const POST_VIDEO_BODY_LIMIT_BYTES = 200 * 1024 * 1024 + 1024 * 1024;
const MESSAGING_UPLOAD_BODY_LIMIT_BYTES = 37 * 1024 * 1024;
const MUSIC_UPLOAD_BODY_LIMIT_BYTES = 77 * 1024 * 1024;
const CHAT_ORGANIZER_BODY_LIMIT_BYTES = 512 * 1024;
const KEY_BACKUP_BODY_LIMIT_BYTES = 16 * 1024 * 1024;
const HISTORY_BACKUP_BODY_LIMIT_BYTES = 12 * 1024 * 1024;
const EPOCH_CHECK_BODY_LIMIT_BYTES = 64 * 1024;
/** D2D recovery envelope caps upstream at 4 MiB (`FSCP_V2_MAX_D2D_ENVELOPE_BYTES_V2`). */
const D2D_RECOVERY_BODY_LIMIT_BYTES = 4 * 1024 * 1024 + 64 * 1024;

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
  if (pathname === "/api/chat-organizer") return CHAT_ORGANIZER_BODY_LIMIT_BYTES;
  if (pathname === "/api/auth/profile/avatar") return AVATAR_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/posts\/[^/]+\/video$/.test(pathname)) return POST_VIDEO_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/posts\/[^/]+\/images$/.test(pathname)) return POST_IMAGES_BODY_LIMIT_BYTES;
  if (/^\/api\/auth\/communities\/[^/]+\/avatar$/.test(pathname)) {
    return POST_IMAGES_BODY_LIMIT_BYTES;
  }
  if (
    pathname === "/api/music/tracks/self" ||
    pathname === "/api/music/tracks/platform" ||
    pathname === "/api/music/artists"
  ) {
    return MUSIC_UPLOAD_BODY_LIMIT_BYTES;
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
  if (CSRF_EXEMPT_PATHS.has(pathname)) return ANONYMOUS_AUTH_BODY_LIMIT_BYTES;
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

/** Double-submit: the header must equal the session-bound cookie. */
function verifyCsrf(request: NextRequest): boolean {
  const cookie = csrfTokenFromRequest(request);
  const header = request.headers.get(CSRF_HEADER_NAME)?.trim();
  if (!cookie || !header) return false;
  return cookie === header;
}

function upstreamBase(): string | null {
  const raw = (
    process.env.FLORA_API_UPSTREAM ??
    process.env.API_UPSTREAM_URL ??
    process.env.FLORA_API_INTERNAL_URL ??
    ""
  )
    .trim()
    .replace(/\/+$/, "");
  return raw.length > 0 ? raw : null;
}

function forwardableHeaders(request: NextRequest): Headers {
  const out = new Headers();
  request.headers.forEach((value, key) => {
    const lower = key.toLowerCase();
    if (!forwardableRequestHeaders.has(lower)) return;
    out.set(key, value);
  });

  // Production Next listens on loopback behind nginx, which overwrites X-Real-IP.
  // Collapse any XFF chain to one hop before passing it to flora-api's trusted-proxy resolver.
  const realIp = request.headers.get("x-real-ip")?.trim();
  const forwardedIp = request.headers
    .get("x-forwarded-for")
    ?.split(",")
    .map((part) => part.trim())
    .filter(Boolean)
    .at(-1);
  const clientIp = realIp || forwardedIp;
  if (clientIp && !clientIp.includes(",")) out.set("x-forwarded-for", clientIp);

  // Credentialed browser calls often omit Authorization (FRI decode, media GETs).
  // Lift media-access JWT → Bearer on any proxied request; never forward Cookie (refresh).
  applyMediaAccessAuthorization(request, out);

  return out;
}

/**
 * When `Authorization` is absent, map the HttpOnly media-access cookie to
 * `Authorization: Bearer` so flora-api optional JWT sees the viewer.
 */
function applyMediaAccessAuthorization(request: NextRequest, headers: Headers): void {
  if (headers.has("authorization")) return;
  for (const name of MEDIA_ACCESS_COOKIE_READ_NAMES) {
    const token = request.cookies.get(name)?.value?.trim();
    if (!token) continue;
    headers.set("authorization", `Bearer ${token}`);
    return;
  }
}

/** Browser origins allowed to call proxy routes cross-origin (comma-separated HTTPS origins). */
function parseProxyCorsOrigins(): Set<string> {
  const raw = (process.env.FLORA_AUTH_PROXY_CORS_ORIGINS ?? "").trim();
  if (!raw.length) return new Set();
  return new Set(
    raw
      .split(",")
      .map((s) => s.trim().replace(/\/+$/, ""))
      .filter(Boolean),
  );
}

function corsAllowedOrigin(request: NextRequest): string | null {
  const origin = request.headers.get("origin")?.trim();
  if (!origin) return null;
  const allowed = parseProxyCorsOrigins();
  if (allowed.size === 0) return null;
  return allowed.has(origin) ? origin : null;
}

/** BFF owns CORS: drop every inherited Access-Control-* header before setting our own. */
function stripAccessControlHeaders(headers: Headers): void {
  const names: string[] = [];
  headers.forEach((_value, name) => {
    if (name.toLowerCase().startsWith("access-control-")) names.push(name);
  });
  for (const name of names) headers.delete(name);
}

function withProxyCors(request: NextRequest, res: Response): Response {
  const allow = corsAllowedOrigin(request);
  if (!allow) return res;
  const h = new Headers(res.headers);
  // Cross-origin callers are non-credentialed by design (`origin_bridge.md`:
  // credentials omitted), so `Access-Control-Allow-Credentials` is never emitted;
  // strip inherited CORS headers so upstream (or a local handler) cannot add it.
  stripAccessControlHeaders(h);
  // Set-Cookie is a list. Copying Headers can drop or comma-join it, which
  // would drop the refresh cookie on the CORS path and end the session with access.
  const cookies = res.headers.getSetCookie();
  if (cookies.length > 0) {
    h.delete("set-cookie");
    for (const cookie of cookies) h.append("set-cookie", cookie);
  }
  h.set("Access-Control-Allow-Origin", allow);
  h.set("Access-Control-Allow-Methods", "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS");
  const reqHdrs = request.headers.get("access-control-request-headers");
  h.set(
    "Access-Control-Allow-Headers",
    reqHdrs && reqHdrs.trim().length > 0 ? reqHdrs : "Content-Type, Authorization",
  );
  h.set("Access-Control-Max-Age", "86400");
  h.append("Vary", "Origin");
  return new Response(res.body, {
    status: res.status,
    statusText: res.statusText,
    headers: h,
  });
}

/** Forwards the request to Flora.API preserving path and query (e.g. /api/auth/*, /api/messaging/*). */
export async function proxyFloraApiRequest(request: NextRequest): Promise<Response> {
  const method = request.method.toUpperCase();
  if (!isIpAllowlistAllowed(request)) {
    return withProxyCors(
      request,
      new Response(JSON.stringify({ error: "Forbidden" }), {
        status: 403,
        headers: { "Cache-Control": "no-store", "Content-Type": "application/json; charset=utf-8" },
      }),
    );
  }
  const pathname = request.nextUrl.pathname;
  if (!isSafeProxyPathname(pathname)) {
    return withProxyCors(
      request,
      new Response(JSON.stringify({ error: "Invalid request path." }), {
        status: 400,
        headers: { "Cache-Control": "no-store", "Content-Type": "application/json; charset=utf-8" },
      }),
    );
  }
  if (pathname === BROWSER_SESSION_PATH && method === "DELETE") {
    const headers = new Headers({ "Cache-Control": "no-store" });
    clearBrowserAuthCookies(headers);
    return new Response(null, { status: 204, headers });
  }

  const browserCookieSession = usesBrowserCookieSession(request);
  if (browserCookieSession && method === "POST" && AUTH_TOKEN_RESPONSE_PATHS.has(pathname)) {
    if (!isTrustedTokenOrigin(request)) {
      const denied = new Headers({
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
      });
      const isRefresh = pathname === "/api/auth/refresh";
      if (isRefresh) clearBrowserAuthCookies(denied);
      return withProxyCors(
        request,
        new Response(
          JSON.stringify({
            error: isRefresh
              ? "Cross-origin refresh is not allowed."
              : "Cross-origin authentication is not allowed.",
          }),
          { status: 403, headers: denied },
        ),
      );
    }
    const contentType = request.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
    if (contentType !== "application/json") {
      const denied = new Headers({
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
      });
      if (pathname === "/api/auth/refresh") clearBrowserAuthCookies(denied);
      return withProxyCors(
        request,
        new Response(JSON.stringify({ error: "Unsupported media type." }), {
          status: 415,
          headers: denied,
        }),
      );
    }
  }

  // CSRF guards cookie-riding browser sessions only. Native clients authenticate with an
  // explicit Bearer header and carry no cookies, so a double-submit token is impossible for
  // them; `usesBrowserCookieSession` already tells the two apart for token responses.
  if (
    browserCookieSession &&
    isStateChangingMethod(method) &&
    !CSRF_EXEMPT_PATHS.has(pathname)
  ) {
    if (!verifyCsrf(request)) {
      const denied = new Headers({
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
      });
      return withProxyCors(
        request,
        new Response(JSON.stringify({ error: "CSRF token missing or invalid." }), {
          status: 403,
          headers: denied,
        }),
      );
    }
  }

  const base = upstreamBase();
  if (!base) {
    console.error("Flora API proxy is not configured");
    return withProxyCors(
      request,
      Response.json({ error: "Сервис API временно недоступен." }, { status: 503 }),
    );
  }

  const targetPath = `${pathname}${request.nextUrl.search}`;
  const targetUrl = `${base}${targetPath}`;

  const headers = forwardableHeaders(request);

  let body: ArrayBuffer | undefined;
  if (method !== "GET" && method !== "HEAD") {
    const bounded = await readBoundedRequestBody(request, requestBodyLimitBytes(method, pathname));
    if (!bounded.ok) {
      const denied = new Headers({
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
      });
      if (pathname === "/api/auth/refresh") clearBrowserAuthCookies(denied);
      return withProxyCors(
        request,
        new Response(JSON.stringify({ error: "Payload too large." }), {
          status: 413,
          headers: denied,
        }),
      );
    }
    if (bounded.body) body = bounded.body;
  }
  if (
    browserCookieSession &&
    request.nextUrl.pathname === "/api/auth/refresh" &&
    method === "POST"
  ) {
    const cookieToken = refreshCookieFromRequest(request);
    if (cookieToken) {
      if (!isSameOrigin(request)) {
        const denied = new Headers({
          "Cache-Control": "no-store",
          "Content-Type": "application/json; charset=utf-8",
        });
        clearBrowserAuthCookies(denied);
        return withProxyCors(
          request,
          new Response(JSON.stringify({ error: "Cross-origin refresh is not allowed." }), {
            status: 403,
            headers: denied,
          }),
        );
      }
      body = new TextEncoder().encode(JSON.stringify({ refreshToken: cookieToken })).buffer;
      headers.set("content-type", "application/json");
    } else if (!refreshTokenFromRequestBody(body)) {
      // A browser refresh without both the HttpOnly cookie and an explicit token is terminal.
      // Forwarding the empty body makes the upstream answer 400, which the client treats as a
      // retryable protocol error and keeps the dead session alive forever.
      const denied = new Headers({
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
      });
      clearBrowserAuthCookies(denied);
      return withProxyCors(
        request,
        new Response(JSON.stringify({ error: "Invalid or expired refresh token." }), {
          status: 401,
          headers: denied,
        }),
      );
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
    return withProxyCors(
      request,
      Response.json({ error: "Сервис API временно недоступен." }, { status: 502 }),
    );
  }

  const responseHeaders = new Headers(upstream.headers);
  responseHopByHop.forEach((name) => {
    responseHeaders.delete(name);
  });
  // CORS headers are owned by `withProxyCors`; never forward upstream
  // Access-Control-* (including Access-Control-Allow-Credentials) to the browser.
  stripAccessControlHeaders(responseHeaders);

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
        const accessToken = accessTokenFromPayload(payload);
        delete payload.refreshToken;
        delete payload.RefreshToken;
        payload[refresh.key] = REFRESH_COOKIE_MARKER;
        responseHeaders.set(
          "Set-Cookie",
          refreshCookie(refresh.token, REFRESH_COOKIE_MAX_AGE_SECONDS),
        );
        responseHeaders.append("Set-Cookie", clearOtherRefreshCookie());
        if (accessToken) {
          responseHeaders.append("Set-Cookie", mediaAccessCookie(accessToken));
        }
        // CSRF token is issued/rotated on session establishment and stays stable
        // across access refresh (refresh does not touch it).
        if (pathname === "/api/auth/login" || pathname === "/api/auth/verify-registration") {
          responseHeaders.append("Set-Cookie", csrfCookie(generateCsrfToken()));
        }
        responseHeaders.set("content-type", "application/json; charset=utf-8");
        return withProxyCors(
          request,
          new Response(JSON.stringify(payload), {
            status: upstream.status,
            statusText: upstream.statusText,
            headers: responseHeaders,
          }),
        );
      }

      return withProxyCors(
        request,
        new Response(responseText, {
          status: upstream.status,
          statusText: upstream.statusText,
          headers: responseHeaders,
        }),
      );
    }

    if (
      browserCookieSession &&
      pathname === "/api/auth/refresh" &&
      (upstream.status === 401 || upstream.status === 403)
    ) {
      clearBrowserAuthCookies(responseHeaders);
    }
  }

  if (
    browserCookieSession &&
    upstream.ok &&
    (pathname === "/api/auth/logout" || pathname === "/api/auth/delete-account")
  ) {
    clearBrowserAuthCookies(responseHeaders);
  }

  // Pre-existing sessions predate the CSRF cookie: bootstrap one on the next successful
  // authenticated (non-exempt) response when none is present. Login/verify-registration
  // already rotate it; refresh keeps it stable; state-changing paths that reached here
  // already carried a valid token, so this never rotates an existing one.
  if (
    browserCookieSession &&
    upstream.ok &&
    !CSRF_EXEMPT_PATHS.has(pathname) &&
    !csrfTokenFromRequest(request)
  ) {
    responseHeaders.append("Set-Cookie", csrfCookie(generateCsrfToken()));
  }

  return withProxyCors(
    request,
    new Response(upstream.body, {
      status: upstream.status,
      statusText: upstream.statusText,
      headers: responseHeaders,
    }),
  );
}

export function floraApiProxyOptions(request: NextRequest): Response {
  return withProxyCors(request, new Response(null, { status: 204 }));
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

/** Bounded fixed-window limiter for the BFF epoch-check hop (flora-api rate-limits the native public path, not `/_internal/*`). */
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
export function resetFscpEpochCheckRateLimitForTests(): void {
  epochCheckBuckets.clear();
}

/**
 * Shell proxy for FSCP epoch check (ADR-16 rev 20.2): same-origin + Bearer access token +
 * CSRF double-submit, rate-limited per IP, forwarded to flora-api `/_internal/fscp/epoch-check`.
 * The DTO is returned unchanged.
 */
export async function proxyFscpEpochCheck(request: NextRequest): Promise<Response> {
  if (!isIpAllowlistAllowed(request)) {
    return Response.json({ error: "Forbidden" }, {
      status: 403,
      headers: { "Cache-Control": "no-store" },
    });
  }
  if (request.method.toUpperCase() !== "POST") {
    return Response.json({ error: "Method not allowed." }, { status: 405 });
  }
  if (!isSameOrigin(request)) {
    return Response.json({ error: "Cross-origin epoch-check is not allowed." }, {
      status: 403,
      headers: { "Cache-Control": "no-store" },
    });
  }
  if (usesBrowserCookieSession(request) && !verifyCsrf(request)) {
    return Response.json({ error: "CSRF token missing or invalid." }, {
      status: 403,
      headers: { "Cache-Control": "no-store" },
    });
  }

  const headers = forwardableHeaders(request);
  if (!headers.has("authorization")) {
    return Response.json({ error: "Authentication required." }, {
      status: 401,
      headers: { "Cache-Control": "no-store" },
    });
  }
  if (epochCheckRateLimited(epochCheckRateLimitKey(request))) {
    return Response.json({ error: "Too many requests." }, {
      status: 429,
      headers: { "Cache-Control": "no-store" },
    });
  }

  const base = upstreamBase();
  if (!base) {
    return Response.json({ error: "Сервис API временно недоступен." }, { status: 503 });
  }

  const bounded = await readBoundedRequestBody(request, EPOCH_CHECK_BODY_LIMIT_BYTES);
  if (!bounded.ok) {
    return Response.json({ error: "Payload too large." }, {
      status: 413,
      headers: { "Cache-Control": "no-store" },
    });
  }
  const raw = bounded.body;
  let upstream: Response;
  try {
    upstream = await fetch(`${base}${FSCP_EPOCH_CHECK_INTERNAL_PATH}`, {
      method: "POST",
      headers,
      body: raw && raw.byteLength > 0 ? raw : undefined,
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
