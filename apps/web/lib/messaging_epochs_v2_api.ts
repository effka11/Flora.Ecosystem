/**
 * Typed client for the FCS-2 v2 epoch POST (`FCS2-5a`, `fscp_v2.md`
 * §3.5–§3.7). The request body is assembled by the Rust FSCP client and
 * forwarded verbatim; this wrapper only carries HTTP and lets the caller
 * classify refusals from the server `code`.
 *
 * Wire shape mirrors `CreateEpochV2RequestDto` of
 * `flora_messaging_contracts::fscp_v2`:
 * - `POST /api/messaging/e2e/epochs` -> `204 No Content` on success.
 * - `403 messaging.e2e.epochs.step_up_required` and `409 ...` are the refusals
 *   the caller inspects through `ApiRequestError.status`/`code`.
 *
 * Every call goes through the Session Coordinator-backed `authorizedFetch` by
 * default; the fetch-shaped seam exists so tests can answer without a session.
 */

import { throwApiRequestError } from "@flora/client-core/api";
import { authorizedFetch } from "@/lib/authorized_fetch";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api";

/** Success marker of the v2 epoch POST; `204` carries no entity. */
export type PostEpochsV2Result = Readonly<{ accepted: true }>;

/** Result of publishing one device bundle (`PUT .../bundle`). */
export type PutV2DeviceBundleResult =
  | Readonly<{ ok: true }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** Parameters of {@link putV2DeviceBundleV2}; the bundle is uploaded verbatim. */
export type PutV2DeviceBundleParams = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  bundle: Record<string, unknown>;
}>;

const EPOCHS_V2_PATH = "/api/messaging/e2e/epochs";

/**
 * POST one v2 epoch (`CreateEpochV2RequestDto`). The body is serialized once
 * and sent unchanged. A `204` — with an empty body or a stray one — resolves
 * to `{ accepted: true }`; the body is never read. Every non-OK response
 * throws `ApiRequestError` carrying the server status and `code`, so
 * `403 epochs.step_up_required` and `409` reach the caller unclassified.
 */
export async function postEpochsV2(
  body: Record<string, unknown>,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<PostEpochsV2Result> {
  const response = await fetchImpl(EPOCHS_V2_PATH, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    return throwApiRequestError(response);
  }
  return { accepted: true };
}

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
 * Publish one device bundle (pending enrollment or active activation) of the addressed device.
 *
 * A 2xx answers `{ ok: true }`. A non-2xx response becomes `{ ok: false, status, code }` so the
 * choreographer can classify revision/account-state refusals without parsing error text; a
 * transport failure propagates unchanged.
 */
export async function putV2DeviceBundleV2(
  params: PutV2DeviceBundleParams,
  fetchImpl: E2eV2Fetch = authorizedFetch,
): Promise<PutV2DeviceBundleResult> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(params.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(params.deviceUuid.trim())}/bundle`;
  const response = await fetchImpl(path, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(params.bundle),
  });
  if (response.ok) return { ok: true };
  return { ok: false, status: response.status, code: await readErrorCode(response) };
}
