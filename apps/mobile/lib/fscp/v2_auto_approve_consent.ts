/**
 * Host-side HTTP adapters for fresh-auth step-up and the v2 auto-approve consent.
 *
 * Two calls: exchange the account password (+ optional TOTP code) for a short-lived step-up
 * token via `POST /api/auth/step-up`, then register the consent that lets an active device
 * auto-approve this pending device. The fetch is injected (`authFetch` by default), so this layer
 * carries no session, storage, retry or UI logic. Password, code and token are never logged and
 * never placed into error text.
 */

import { authFetch } from "@flora/client-core/api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2AutoApproveConsentFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Closed failure vocabulary of `POST /api/auth/step-up`. */
export type V2StepUpFailureCode =
  | "two_factor_required"
  | "invalid_credentials"
  | "invalid_request"
  | "unavailable"
  | "malformed"
  | "network";

/** Issued step-up token with its server TTL, or a closed failure. */
export type V2StepUpTokenResult =
  | Readonly<{ ok: true; stepUpToken: string; expiresInSeconds: number }>
  | Readonly<{ ok: false; code: V2StepUpFailureCode; message?: string }>;

/** The consent registration: recorded, or the HTTP failure with its status and server code. */
export type V2AutoApproveConsentResult =
  | Readonly<{ ok: true }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

const STEP_UP_ERROR_CODES: Readonly<Record<string, V2StepUpFailureCode>> = {
  "auth.step_up.two_factor_required": "two_factor_required",
  "auth.step_up.invalid_two_factor_code": "invalid_credentials",
  "auth.step_up.invalid_credentials": "invalid_credentials",
  "auth.step_up.invalid_request": "invalid_request",
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

async function readJsonObject(response: Response): Promise<Record<string, unknown> | null> {
  try {
    const body: unknown = await response.json();
    return isRecord(body) ? body : null;
  } catch {
    return null;
  }
}

/** The first string under `code` or `Code`; `null` when the error body carries none. */
function readErrorCode(body: Record<string, unknown> | null): string | null {
  if (body === null) return null;
  if (typeof body.code === "string") return body.code;
  if (typeof body.Code === "string") return body.Code;
  return null;
}

/** The first server error text under `error`/`Error`/`message`/`Message`, when present. */
function readErrorMessage(body: Record<string, unknown> | null): string | undefined {
  if (body === null) return undefined;
  for (const key of ["error", "Error", "message", "Message"]) {
    const value = body[key];
    if (isNonBlankString(value)) return value;
  }
  return undefined;
}

function readString(body: Record<string, unknown>, keys: readonly string[]): string | null {
  for (const key of keys) {
    const value = body[key];
    if (isNonBlankString(value)) return value;
  }
  return null;
}

function readPositiveNumber(body: Record<string, unknown>, keys: readonly string[]): number | null {
  for (const key of keys) {
    const value = body[key];
    if (typeof value === "number" && Number.isFinite(value) && value > 0) return value;
  }
  return null;
}

/**
 * Exchange the account password (+ optional TOTP code) for a step-up token.
 *
 * The password is sent as entered and never trimmed or logged; `twoFactorCode` is omitted when
 * absent. A 2xx body is parsed strictly (camelCase, PascalCase fallback) and an invalid shape is
 * reported as `malformed`. A non-2xx `code` maps onto the closed failure vocabulary, unknown codes
 * become `unavailable`, and a transport throw becomes `network`; the function never rejects.
 */
export async function requestV2StepUpToken(
  password: string,
  twoFactorCode?: string,
  fetchImpl: V2AutoApproveConsentFetch = authFetch,
): Promise<V2StepUpTokenResult> {
  const body: Record<string, unknown> = { password };
  if (twoFactorCode !== undefined) {
    body.twoFactorCode = twoFactorCode;
  }

  let response: Response;
  try {
    response = await fetchImpl("/api/auth/step-up", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  } catch {
    return { ok: false, code: "network" };
  }

  if (!response.ok) {
    const errorBody = await readJsonObject(response);
    const code = readErrorCode(errorBody);
    const mapped = code === null ? undefined : STEP_UP_ERROR_CODES[code];
    const message = readErrorMessage(errorBody);
    return {
      ok: false,
      code: mapped ?? "unavailable",
      ...(message !== undefined ? { message } : {}),
    };
  }

  const payload = await readJsonObject(response);
  if (payload === null) {
    return { ok: false, code: "malformed" };
  }
  const stepUpToken = readString(payload, ["stepUpToken", "StepUpToken"]);
  const expiresInSeconds = readPositiveNumber(payload, ["expiresInSeconds", "ExpiresInSeconds"]);
  if (stepUpToken === null || expiresInSeconds === null) {
    return { ok: false, code: "malformed" };
  }
  return { ok: true, stepUpToken, expiresInSeconds };
}

const AUTO_APPROVE_CONSENT_SUFFIX = "/auto-approve-consent";

/**
 * Register the auto-approve consent of the addressed pending device; the server answers `204`.
 *
 * Any 2xx means the consent was stored. A non-2xx response is mapped to its status and server
 * code so the caller can drop a rejected step-up token, and a transport failure rejects unchanged
 * like the other v2 host adapters.
 */
export async function postV2AutoApproveConsent(
  params: Readonly<{ keyEpochId: string; deviceUuid: string; stepUpToken: string }>,
  fetchImpl: V2AutoApproveConsentFetch = authFetch,
): Promise<V2AutoApproveConsentResult> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}${AUTO_APPROVE_CONSENT_SUFFIX}`;
  const response = await fetchImpl(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ stepUpToken: params.stepUpToken }),
  });

  if (response.ok) return { ok: true };
  const errorBody = await readJsonObject(response);
  return { ok: false, status: response.status, code: readErrorCode(errorBody) };
}
