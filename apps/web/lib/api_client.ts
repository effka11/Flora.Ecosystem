import {
  configureApiClient,
  ensureFreshAccessToken as ensureCoreAccessToken,
  getApiClientConfig,
  refreshSession as refreshCoreSession,
  refreshSessionIfPossible as refreshCoreSessionIfPossible,
  supersedeSessionRefresh,
  syncStoredSessionTokens as syncCoreSessionTokens,
  type SessionRefreshOutcome,
} from "@flora/client-core/api";
import { redirectToLogin } from "./login_redirect";
import { buildWebDeviceProofHeader } from "@/lib/fscp/v2_device_proof";
import {
  runWebAuthExclusive,
  webSessionStore,
} from "./session_store";

const DEFAULT_FETCH_TIMEOUT_MS = 15_000;
// Two coordinator attempts plus its 500 ms ambiguity delay finish before the
// 16 s Web-Lock acquisition bound, so login/logout never bypass a live retry.
const REFRESH_FETCH_TIMEOUT_MS = 7_000;
const CSRF_HEADER_NAME = "x-flora-csrf";
/** Production reads only the `__Host-` cookie: a bare cookie can be planted by a sibling subdomain. */
export function csrfCookieNamesForEnv(production: boolean): readonly string[] {
  return production ? ["__Host-flora_csrf"] : ["__Host-flora_csrf", "flora_csrf"];
}
const CSRF_COOKIE_NAMES: readonly string[] = csrfCookieNamesForEnv(
  process.env.NODE_ENV === "production",
);
let apiClientInitialized = false;

/** Session-bound double-submit CSRF token from the (non-HttpOnly) cookie. */
function readCsrfToken(): string | null {
  if (typeof document === "undefined") return null;
  const jar = document.cookie;
  if (!jar) return null;
  const cookies = new Map<string, string>();
  for (const part of jar.split(";")) {
    const eq = part.indexOf("=");
    if (eq < 0) continue;
    const name = part.slice(0, eq).trim();
    const value = part.slice(eq + 1).trim();
    if (value) cookies.set(name, value);
  }
  for (const name of CSRF_COOKIE_NAMES) {
    const value = cookies.get(name);
    if (!value) continue;
    try {
      return decodeURIComponent(value);
    } catch {
      // Ignore a malformed cookie and try the next accepted name.
    }
  }
  return null;
}

function isStateChangingMethod(method?: string): boolean {
  return method === "POST" || method === "PUT" || method === "PATCH" || method === "DELETE";
}

function withCsrfHeader(init: RequestInit): RequestInit {
  if (!isStateChangingMethod(init.method)) return init;
  const headers = new Headers(init.headers);
  if (headers.has(CSRF_HEADER_NAME)) return init;
  const token = readCsrfToken();
  if (!token) return init;
  headers.set(CSRF_HEADER_NAME, token);
  return { ...init, headers };
}

/** Browser API root. Empty means same-origin Next proxy routes. */
export function resolvePublicApiRoot(): string {
  return (process.env.NEXT_PUBLIC_API_BASE_URL ?? "").trim().replace(/\/+$/, "");
}

export function publicApiUrl(path: string): string {
  const root = resolvePublicApiRoot();
  const suffix = path.startsWith("/") ? path : `/${path}`;
  return root ? `${root}${suffix}` : suffix;
}

export function authPublicFetchUrl(path: string): string {
  return publicApiUrl(path);
}

function scheduleUnauthorizedRedirect(): void {
  if (typeof window === "undefined") return;
  if (window.location.pathname === "/login") return;
  // Best-effort HttpOnly cookie tombstone; localStorage is already cleared by the coordinator.
  clearBrowserSessionCookie();
  redirectToLogin();
}

function combineAbortSignals(
  timeoutController: AbortController,
  external: AbortSignal | null | undefined,
): () => void {
  if (!external) return () => undefined;
  if (external.aborted) {
    timeoutController.abort(external.reason);
    return () => undefined;
  }
  const abort = () => timeoutController.abort(external.reason);
  external.addEventListener("abort", abort, { once: true });
  return () => external.removeEventListener("abort", abort);
}

/**
 * All Web auth requests are bounded so a held Web Lock cannot stall indefinitely.
 * `timeoutMs <= 0` — без таймера (SSE: сигнал вызывающего живёт на всё тело потока).
 */
export async function webApiFetch(
  input: RequestInfo | URL,
  init: RequestInit = {},
  timeoutMs = DEFAULT_FETCH_TIMEOUT_MS,
): Promise<Response> {
  init = withCsrfHeader(init);
  if (init.signal?.aborted) {
    throw new DOMException("The operation was aborted.", "AbortError");
  }
  // SSE: без timeout-AbortController (иначе detach после headers рвёт поток).
  // Не `return fetch()` / голый `await fetch()`: при abort Chrome даёт TypeError
  // "Failed to fetch", и Next dev overlay иногда логирует это как unhandledRejection,
  // даже когда async-caller ловит ошибку. Явный .then() помечает rejection handled.
  if (timeoutMs <= 0) {
    return new Promise<Response>((resolve, reject) => {
      fetch(input, init).then(
        resolve,
        (error: unknown) => {
          if (init.signal?.aborted) {
            reject(new DOMException("The operation was aborted.", "AbortError"));
            return;
          }
          reject(error);
        },
      );
    });
  }
  const controller = new AbortController();
  const detach = combineAbortSignals(controller, init.signal);
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(input, { ...init, signal: controller.signal });
  } catch (error) {
    // Chrome often surfaces abort as TypeError "Failed to fetch", not AbortError.
    if (controller.signal.aborted || init.signal?.aborted) {
      throw new DOMException("The operation was aborted.", "AbortError");
    }
    throw error;
  } finally {
    clearTimeout(timer);
    detach();
  }
}

export function isAuthRefreshRequest(input: RequestInfo | URL): boolean {
  const rawUrl =
    typeof input === "string"
      ? input
      : "url" in input
        ? input.url
        : input.href;
  const baseUrl =
    typeof window === "undefined" ? "http://localhost/" : window.location.href;
  try {
    return new URL(rawUrl, baseUrl).pathname.endsWith("/api/auth/refresh");
  } catch {
    return false;
  }
}

function isEventStreamRequest(init?: RequestInit): boolean {
  if (!init?.headers) return false;
  const accept = new Headers(init.headers).get("accept") ?? "";
  return accept.includes("text/event-stream");
}

const webClientCoreFetch = (async (input: RequestInfo | URL, init?: RequestInit) =>
  webApiFetch(
    input,
    init,
    // SSE: timeoutMs=0 — без второго AbortController (иначе detach рвёт поток после headers).
    isEventStreamRequest(init)
      ? 0
      : isAuthRefreshRequest(input)
        ? REFRESH_FETCH_TIMEOUT_MS
        : DEFAULT_FETCH_TIMEOUT_MS,
  )) as typeof fetch;

/** Safe for eager imports and HMR; configuring API never controls sodium setup. */
export function initWebApiClient(): void {
  try {
    const existing = getApiClientConfig();
    if (
      existing.session === webSessionStore &&
      existing.retrySafeRefreshBackend === true
    ) {
      apiClientInitialized = true;
      return;
    }
  } catch {
    // No configured client yet.
  }

  configureApiClient({
    apiBaseUrl: resolvePublicApiRoot(),
    session: webSessionStore,
    clientIdentity: {
      platform: "web",
      appVersion: process.env.NEXT_PUBLIC_APP_VERSION ?? "0.16.0-alpha",
    },
    fetchImpl: webClientCoreFetch,
    runRefreshExclusive: runWebAuthExclusive,
    retrySafeRefreshBackend: true,
    onUnauthorized: scheduleUnauthorizedRedirect,
    deviceProofHeader: buildWebDeviceProofHeader,
  });
  apiClientInitialized = true;
}

export async function refreshSession(): Promise<SessionRefreshOutcome> {
  initWebApiClient();
  return refreshCoreSession();
}

export async function refreshSessionIfPossible(): Promise<boolean> {
  initWebApiClient();
  return refreshCoreSessionIfPossible();
}

export async function ensureFreshAccessToken(options?: { skewMs?: number }): Promise<void> {
  initWebApiClient();
  await ensureCoreAccessToken(options);
}

export async function syncStoredSessionTokens(options?: { skewMs?: number }): Promise<void> {
  initWebApiClient();
  await syncCoreSessionTokens(options);
}

export function supersedeWebSessionRefresh(): void {
  initWebApiClient();
  supersedeSessionRefresh();
}

/** Best-effort cookie cleanup is ordered after any in-flight cookie mutation. */
export function clearBrowserSessionCookie(): Promise<void> {
  if (typeof window === "undefined" || resolvePublicApiRoot()) return Promise.resolve();
  return runWebAuthExclusive(async () => {
    await webApiFetch("/api/auth/browser-session", {
      method: "DELETE",
      credentials: "same-origin",
      keepalive: true,
    });
  }).catch(() => {
    // The canonical tombstone remains authoritative; retry on a later explicit logout.
  });
}

export { runWebAuthExclusive };
