/**
 * Web host adapters for v2 auto-approve consent and the login step-up exchange.
 *
 * `POST .../epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent` registers the short-lived
 * consent that lets an active device of the same epoch auto-approve this pending device. The body
 * carries only `stepUpToken`, never logged and never placed into an error text. The fetch seam is
 * injectable and defaults to the Session Coordinator-backed `authorizedFetch`.
 */

import { apiRequestStepUp, type StepUpResult } from "@/lib/auth";
import { authorizedFetch } from "@/lib/authorized_fetch";
import { recordV2StepUp } from "./v2_step_up_store";

/** The fetch-shaped seam; `authorizedFetch` by default. */
export type V2AutoApproveConsentFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Consent registration: recorded, or the HTTP failure with its status and server code. */
export type V2AutoApproveConsentResult =
  | Readonly<{ ok: true }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

async function readErrorCode(response: Response): Promise<string | null> {
  try {
    const body: unknown = await response.json();
    if (!isRecord(body)) return null;
    if (typeof body.code === "string" && body.code.trim().length > 0) return body.code;
    if (typeof body.Code === "string" && body.Code.trim().length > 0) return body.Code;
    return null;
  } catch {
    return null;
  }
}

/**
 * Register the auto-approve consent of the addressed pending device; the server answers `204`.
 *
 * Any 2xx means the consent was stored. A non-2xx response becomes `{ ok: false, status, code }`
 * so the caller can drop a rejected step-up token; a transport failure propagates unchanged.
 */
export async function postV2AutoApproveConsent(
  params: Readonly<{ keyEpochId: string; deviceUuid: string; stepUpToken: string }>,
  fetchImpl: V2AutoApproveConsentFetch = authorizedFetch,
): Promise<V2AutoApproveConsentResult> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}/auto-approve-consent`;
  const response = await fetchImpl(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ stepUpToken: params.stepUpToken }),
  });
  if (response.ok) return { ok: true };
  return { ok: false, status: response.status, code: await readErrorCode(response) };
}

export type AcquireV2StepUpDeps = Readonly<{
  requestStepUp?: (password: string, twoFactorCode?: string) => Promise<StepUpResult>;
}>;

/**
 * Exchange the just-proven account password for a step-up token and keep it in memory.
 *
 * A 2FA challenge is returned unchanged and nothing is recorded; a thrown transport/API error
 * propagates. Blank passwords are still sent only when the caller already validated them, the
 * auth helper owns its error text and no token/password appears in a returned message.
 */
export async function acquireV2StepUp(
  ownerUserUuid: string,
  password: string,
  twoFactorCode?: string,
  deps: AcquireV2StepUpDeps = {},
): Promise<StepUpResult> {
  const result = await (deps.requestStepUp ?? apiRequestStepUp)(password, twoFactorCode);
  if ("stepUpToken" in result && typeof result.stepUpToken === "string") {
    recordV2StepUp(ownerUserUuid, result.stepUpToken, result.expiresInSeconds);
  }
  return result;
}
