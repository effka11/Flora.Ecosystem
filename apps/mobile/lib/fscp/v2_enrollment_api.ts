/**
 * Host-side HTTP adapters for the frozen v2 enrollment port (`FscpV2EnrollmentApi`).
 *
 * Exactly two calls: read the account's current primary epoch and publish one §3.2 pending
 * bundle. The fetch is injected (`authFetch` by default), so this layer carries no session,
 * retry or UI logic. A non-2xx response becomes an `ok: false` result with the server code,
 * letting the choreographer tell conflict and account-state rejections apart; a transport
 * failure is not caught and rejects the caller unchanged.
 */

import { authFetch } from "@flora/client-core/api";
import type { FscpV2EnrollmentPrimaryEpoch } from "../../modules/flora_client_ffi/src/v2_enrollment";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2EnrollmentFetch = (path: string, init?: RequestInit) => Promise<Response>;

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

function malformed(status: number): FscpV2EnrollmentPrimaryEpoch {
  return { ok: false, status, code: "malformed" };
}

/**
 * Read the owner's current v2 primary epoch from the device list.
 *
 * A foreign or unknown account answers an empty list, never `404`. A 2xx body is parsed
 * strictly: the primary epoch is a string or `null`, and every device entry must carry
 * non-blank `deviceUuid`/`deviceKeyId`. A malformed body is reported as `code: "malformed"`
 * rather than thrown; only a transport failure rejects.
 */
export async function getV2EnrollmentPrimaryEpoch(
  ownerUserUuid: string,
  fetchImpl: V2EnrollmentFetch = authFetch,
): Promise<FscpV2EnrollmentPrimaryEpoch> {
  const path = `/api/messaging/e2e/users/${encodeURIComponent(ownerUserUuid.trim())}/devices`;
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

  const primaryKeyEpochId = body.primaryKeyEpochId;
  if (primaryKeyEpochId !== null && !isNonBlankString(primaryKeyEpochId)) {
    return malformed(response.status);
  }
  const devices = body.devices;
  if (!Array.isArray(devices)) return malformed(response.status);
  const devicesValid = devices.every(
    (device) =>
      isRecord(device) &&
      isNonBlankString(device.deviceUuid) &&
      isNonBlankString(device.deviceKeyId),
  );
  if (!devicesValid) return malformed(response.status);

  return { ok: true, primaryKeyEpochId };
}

/**
 * Publish one pending §3.2 bundle of the addressed device; the server answers `204`.
 *
 * Any 2xx means the bundle was stored. A non-2xx response is mapped to its status and server
 * code so the choreographer decides the outcome, and a transport failure rejects unchanged.
 */
export async function putV2PendingBundle(
  params: Readonly<{ keyEpochId: string; deviceUuid: string; bundle: Record<string, unknown> }>,
  fetchImpl: V2EnrollmentFetch = authFetch,
): Promise<Readonly<{ ok: true }> | Readonly<{ ok: false; status: number; code: string | null }>> {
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
