/**
 * Host-side HTTP adapter for the v2 single-OPK lease (FCS2-5b, §3.3).
 *
 * One call: lease the next one-time pre-key of an addressed recipient device and receive that
 * device's published active bundle together with the lease descriptor. The fetch is injected
 * (`authFetch` by default), so this layer carries no session, retry, storage or UI logic. A
 * non-2xx response becomes an `ok: false` result with the server code; a transport failure is
 * not caught and rejects the caller unchanged.
 *
 * The lease is an idempotency handle, not a trust anchor: the recipient bundle is returned
 * exactly as the server sent it, and the caller verifies the §3.2 signature before use.
 */

import { authFetch } from "@flora/client-core/api";

/** The fetch-shaped seam; the session-backed `authFetch` by default. */
export type V2PreKeyLeaseFetch = (path: string, init?: RequestInit) => Promise<Response>;

/** Everything one lease needs; `keyEpochId` and `deviceUuid` travel in the path. */
export type V2PreKeyLeaseRequest = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  recipientUserUuid: string;
  recipientDeviceUuid: string;
  recipientDeviceKeyId: string;
  idempotencyKey: string;
}>;

/** The server-side lease record §3.3; `leaseId` is an opaque idempotency handle. */
export type V2PreKeyLeaseDescriptor = Readonly<{
  leaseId: string;
  reservedByDeviceUuid: string;
  expiresAt: string;
  preKeyId: string;
}>;

/** The lease: the recipient bundle with its descriptor, or the HTTP failure. */
export type V2PreKeyLeaseResult =
  | Readonly<{
      ok: true;
      deviceKeyBundle: Record<string, unknown>;
      lease: V2PreKeyLeaseDescriptor;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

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

function malformed(status: number): V2PreKeyLeaseResult {
  return { ok: false, status, code: "malformed" };
}

/** The four non-blank strings of `PreKeyLeaseDescriptorV2Dto` §3.3, or `null`. */
function parseLease(value: unknown): V2PreKeyLeaseDescriptor | null {
  if (!isRecord(value)) return null;
  const { leaseId, reservedByDeviceUuid, expiresAt, preKeyId } = value;
  if (
    !isNonBlankString(leaseId) ||
    !isNonBlankString(reservedByDeviceUuid) ||
    !isNonBlankString(expiresAt) ||
    !isNonBlankString(preKeyId)
  ) {
    return null;
  }
  return { leaseId, reservedByDeviceUuid, expiresAt, preKeyId };
}

/**
 * Lease one one-time pre-key of the addressed recipient device.
 *
 * The body carries the recipient and the idempotency key verbatim; only the path ids are
 * trimmed. A 2xx body is parsed strictly: `deviceKeyBundle` must be a plain object and
 * `lease` must carry the four non-blank strings of `PreKeyLeaseDescriptorV2Dto`. Anything
 * else is reported as `code: "malformed"` rather than thrown; only a transport failure
 * rejects.
 */
export async function leaseV2PreKey(
  request: V2PreKeyLeaseRequest,
  fetchImpl: V2PreKeyLeaseFetch = authFetch,
): Promise<V2PreKeyLeaseResult> {
  const path =
    `/api/messaging/e2e/epochs/${encodeURIComponent(request.keyEpochId.trim())}` +
    `/devices/${encodeURIComponent(request.deviceUuid.trim())}/pre-key`;
  const body = {
    recipientUserUuid: request.recipientUserUuid,
    recipientDeviceUuid: request.recipientDeviceUuid,
    recipientDeviceKeyId: request.recipientDeviceKeyId,
    idempotencyKey: request.idempotencyKey,
  };
  const response = await fetchImpl(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });

  if (!response.ok) {
    return { ok: false, status: response.status, code: await readErrorCode(response) };
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    return malformed(response.status);
  }
  if (!isRecord(payload)) return malformed(response.status);

  const deviceKeyBundle = payload.deviceKeyBundle;
  if (!isRecord(deviceKeyBundle)) return malformed(response.status);

  const lease = parseLease(payload.lease);
  if (lease === null) return malformed(response.status);

  return { ok: true, deviceKeyBundle, lease };
}
