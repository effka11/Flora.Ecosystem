/**
 * Host-side HTTP adapters for the frozen v2 device activation port (FCS2-5b).
 *
 * Two calls: read the owner-scoped approval record of a pending device, which proves an
 * active device has signed it, and publish the active §3.2 bundle. The active upload is the
 * same `PUT .../bundle` endpoint as the pending upload, so it delegates to
 * `putV2PendingBundle` instead of carrying a second copy of the HTTP logic. The fetch is
 * injected (`authFetch` by default), so this layer carries no session, retry, storage or UI
 * logic. A non-2xx response becomes an `ok: false` result with the server code; a transport
 * failure is not caught and rejects the caller unchanged.
 */

import { authFetch } from "@flora/client-core/api";
import { putV2PendingBundle } from "./v2_enrollment_api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2ActivationFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** The owner-scoped approval read: the record exists and parsed, or the HTTP failure. */
export type V2DeviceApprovalRead =
  | Readonly<{ ok: true }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** Everything one active-bundle upload needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2ActiveBundleParams = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  bundle: Record<string, unknown>;
}>;

/** The active-bundle upload: stored, or the HTTP failure. */
export type V2ActiveBundleResult =
  | Readonly<{ ok: true }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** The seven non-blank strings of `DeviceApprovalV2ResponseDto` (§3.4). */
const APPROVAL_RESPONSE_FIELDS = [
  "approvingDeviceUuid",
  "newDeviceKeyId",
  "newDeviceSigningEd25519PublicKeyBase64Url",
  "newDeviceSigningMlDsa65PublicKeyBase64Url",
  "approvalSignatureBase64Url",
  "approvalMlDsa65SignatureBase64Url",
  "approvedAt",
] as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** The first string under `code` or `Code`; `null` when the error body carries none. */
async function readErrorCode(response: Response): Promise<string | null> {
  let body: unknown = null;
  try {
    body = await response.json();
  } catch {
    return null;
  }
  if (!isRecord(body)) return null;
  if (typeof body.code === "string") return body.code;
  if (typeof body.Code === "string") return body.Code;
  return null;
}

function malformed(status: number): V2DeviceApprovalRead {
  return { ok: false, status, code: "malformed" };
}

/**
 * Read the approval record of the addressed device from the owner's account.
 *
 * The server answers `404` for an unknown or foreign device, so another account cannot probe
 * the record. A 2xx body is parsed strictly: every field of `DeviceApprovalV2ResponseDto`
 * must be a non-blank string. Anything else is reported as `code: "malformed"` rather than
 * thrown; only a transport failure rejects.
 */
export async function getV2DeviceApproval(
  deviceUuid: string,
  fetchImpl: V2ActivationFetch = authFetch,
): Promise<V2DeviceApprovalRead> {
  const path = `/api/messaging/devices/${encodeURIComponent(deviceUuid.trim())}/approve`;
  const response = await fetchImpl(path, { method: "GET" });

  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let body: unknown;
  try {
    body = await response.json();
  } catch {
    return malformed(response.status);
  }
  if (!isRecord(body)) return malformed(response.status);
  if (!APPROVAL_RESPONSE_FIELDS.every((field) => isNonBlankString(body[field]))) {
    return malformed(response.status);
  }

  return { ok: true };
}

/**
 * Publish the active §3.2 bundle of the addressed device; the server answers `204`.
 *
 * This is the same `PUT .../bundle` endpoint as the pending upload: the server flips the
 * stored pending bundle to active once the approval record exists (D30), so the HTTP logic
 * stays in `putV2PendingBundle` and is only delegated to here.
 */
export function putV2ActiveBundle(
  params: V2ActiveBundleParams,
  fetchImpl: V2ActivationFetch = authFetch,
): Promise<V2ActiveBundleResult> {
  return putV2PendingBundle(params, fetchImpl);
}
